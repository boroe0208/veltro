use super::Launcher;
use crate::{
    platform::IconLoader,
    search::{Hit, Index, Target},
};
use gpui::{Context, RenderImage, Task, Window, prelude::*};
use std::{collections::HashMap, sync::Arc};

const CAPACITY: usize = 128;
const BATCH: usize = 3;

// The loader and all native Shell objects stay on one background thread.
fn load_batch(batch: Vec<(usize, Target)>, side: i32, generation: u64) -> Vec<(usize, Cached)> {
    let Some(loader) = IconLoader::new(side) else {
        return Vec::new();
    };
    batch
        .into_iter()
        .map(|(id, target)| {
            let image = loader
                .load(&target)
                .map(|pixels| Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])));
            (
                id,
                Cached {
                    image,
                    last_seen: generation,
                },
            )
        })
        .collect()
}

struct Cached {
    image: Option<Arc<RenderImage>>,
    last_seen: u64,
}

#[derive(Default)]
pub(super) struct IconCache {
    entries: HashMap<usize, Cached>,
    task: Option<Task<()>>,
    side: i32,
    generation: u64,
}

impl IconCache {
    pub fn get(&self, id: usize) -> Option<&Arc<RenderImage>> {
        self.entries.get(&id)?.image.as_ref()
    }

    fn evict_oldest(&mut self) -> Option<Cached> {
        let (&id, _) = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.last_seen)?;
        self.entries.remove(&id)
    }

    pub fn clear(&mut self, window: &mut Window) {
        self.task = None;
        for image in self.entries.drain().filter_map(|(_, entry)| entry.image) {
            let _ = window.drop_image(image);
        }
    }

    pub fn request(
        &mut self,
        page: &[Hit],
        index: &Index,
        window: &mut Window,
        cx: &mut Context<Launcher>,
    ) {
        // Cancel pending batches when the query, page, or index changes.
        self.task = None;
        self.generation += 1;
        if page.is_empty() {
            return;
        }
        let side = (32. * window.scale_factor()).ceil() as i32;
        if self.side != side {
            self.clear(window);
            self.side = side;
        }

        let mut missing = Vec::new();
        for hit in page {
            if let Some(entry) = self.entries.get_mut(&hit.id) {
                entry.last_seen = self.generation;
            } else {
                missing.push((hit.id, index.app(hit.id).target.clone()));
            }
        }
        if missing.is_empty() {
            return;
        }
        // Evict only cold entries. A full cache should never flush the visible icons.
        while self.entries.len() + missing.len() > CAPACITY {
            let Some(entry) = self.evict_oldest() else {
                break;
            };
            if let Some(image) = entry.image {
                let _ = window.drop_image(image);
            }
        }

        let generation = self.generation;
        self.task = Some(cx.spawn(async move |this, cx| {
            // Keep long pages responsive and repaint once per batch.
            let mut pending = missing.into_iter();
            while pending.len() != 0 {
                let batch = pending.by_ref().take(BATCH).collect();
                let icons = cx
                    .background_spawn(async move { load_batch(batch, side, generation) })
                    .await;
                if this
                    .update(cx, |this, cx| {
                        if this.icons.generation == generation && !icons.is_empty() {
                            this.icons.entries.extend(icons);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evicts_only_the_least_recently_visible_icon() {
        let mut cache = IconCache::default();
        for id in 0..CAPACITY {
            cache.entries.insert(
                id,
                Cached {
                    image: None,
                    last_seen: id as u64,
                },
            );
        }
        cache.entries.get_mut(&0).unwrap().last_seen = CAPACITY as u64;
        cache.evict_oldest();
        assert_eq!(cache.entries.len(), CAPACITY - 1);
        assert!(cache.entries.contains_key(&0));
        assert!(!cache.entries.contains_key(&1));
    }
}
