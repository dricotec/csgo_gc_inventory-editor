//! Downloads, and thumbnails loaded on background threads.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};

const WORKERS: usize = 8;
const MAX_WAITING: usize = 160;
const MAX_TEXTURES: usize = 600;
const RETRY_AFTER: Duration = Duration::from_secs(30);
const THUMB_WIDTH: u32 = 360;

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .user_agent("csgo-inventory-editor")
        .build()
        .into()
}

pub fn get(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>, String> {
    let mut response = agent.get(url).call().map_err(|e| e.to_string())?;
    response
        .body_mut()
        .with_config()
        .limit(200 << 20)
        .read_to_vec()
        .map_err(|e| e.to_string())
}

enum Slot {
    Waiting,
    Failed(Instant),
    Ready {
        texture: TextureHandle,
        used: u64,
        since: Instant,
    },
}

type Jobs = Arc<(Mutex<Vec<String>>, Condvar)>;

pub struct Images {
    slots: HashMap<String, Slot>,
    jobs: Jobs,
    done: Receiver<(String, Option<ColorImage>)>,
    frame: u64,
}

pub enum Thumb {
    Loading,
    Missing,
    /// The picture, and when it first appeared.
    Ready(TextureHandle, Instant),
}

impl Images {
    pub fn new(ctx: &egui::Context, cache: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(&cache);
        let jobs: Jobs = Arc::default();
        let (tx, done) = channel();
        let agent = agent();
        for _ in 0..WORKERS {
            let (jobs, tx, ctx) = (jobs.clone(), tx.clone(), ctx.clone());
            let (agent, cache) = (agent.clone(), cache.clone());
            std::thread::spawn(move || worker(&jobs, &tx, &ctx, &agent, &cache));
        }
        Images {
            slots: HashMap::new(),
            jobs,
            done,
            frame: 0,
        }
    }

    /// Never downloads anything.
    #[cfg(test)]
    pub fn idle() -> Self {
        Images {
            slots: HashMap::new(),
            jobs: Jobs::default(),
            done: channel().1,
            frame: 0,
        }
    }

    /// Call once per frame: takes in finished images and drops old ones.
    pub fn poll(&mut self, ctx: &egui::Context) {
        self.frame += 1;
        while let Ok((url, image)) = self.done.try_recv() {
            let slot = match image {
                Some(image) => Slot::Ready {
                    texture: ctx.load_texture(&url, image, TextureOptions::LINEAR),
                    used: self.frame,
                    since: Instant::now(),
                },
                None => Slot::Failed(Instant::now()),
            };
            self.slots.insert(url, slot);
        }
        if self.slots.len() > MAX_TEXTURES + 100 {
            let mut ages: Vec<u64> = self.slots.values().filter_map(age).collect();
            if ages.len() > MAX_TEXTURES {
                ages.sort_unstable();
                // Never drop what was just on screen.
                let cutoff = ages[ages.len() - MAX_TEXTURES].min(self.frame.saturating_sub(2));
                self.slots.retain(|_, s| age(s).is_none_or(|a| a >= cutoff));
            }
        }
    }

    pub fn get(&mut self, url: &str) -> Thumb {
        if url.is_empty() {
            return Thumb::Missing;
        }
        match self.slots.get_mut(url) {
            Some(Slot::Ready {
                texture,
                used,
                since,
            }) => {
                *used = self.frame;
                return Thumb::Ready(texture.clone(), *since);
            }
            Some(Slot::Waiting) => return Thumb::Loading,
            Some(Slot::Failed(at)) if at.elapsed() < RETRY_AFTER => return Thumb::Missing,
            _ => {}
        }
        self.slots.insert(url.to_owned(), Slot::Waiting);
        let (lock, wake) = &*self.jobs;
        let mut jobs = lock.lock().unwrap();
        // The newest request is served first; ones scrolled far past are dropped.
        jobs.push(url.to_owned());
        if jobs.len() > MAX_WAITING {
            let old = jobs.remove(0);
            self.slots.remove(&old);
        }
        wake.notify_one();
        Thumb::Loading
    }

    #[cfg(feature = "shots")]
    pub fn busy(&self) -> bool {
        self.slots.values().any(|s| matches!(s, Slot::Waiting))
    }
}

fn age(slot: &Slot) -> Option<u64> {
    match slot {
        Slot::Ready { used, .. } => Some(*used),
        _ => None,
    }
}

fn worker(
    jobs: &Jobs,
    tx: &Sender<(String, Option<ColorImage>)>,
    ctx: &egui::Context,
    agent: &ureq::Agent,
    cache: &Path,
) {
    loop {
        let url = {
            let (lock, wake) = &**jobs;
            let mut jobs = lock.lock().unwrap();
            loop {
                match jobs.pop() {
                    Some(url) => break url,
                    None => jobs = wake.wait(jobs).unwrap(),
                }
            }
        };
        let image = load(&url, agent, cache);
        if tx.send((url, image)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn load(url: &str, agent: &ureq::Agent, cache: &Path) -> Option<ColorImage> {
    let mut hasher = std::hash::DefaultHasher::new();
    url.hash(&mut hasher);
    let file = cache.join(format!("{:016x}.png", hasher.finish()));
    let saved = std::fs::read(&file)
        .ok()
        .and_then(|bytes| image::load_from_memory(&bytes).ok());
    let picture = match saved {
        Some(picture) => picture,
        None => {
            let bytes = get(agent, url).ok()?;
            let mut picture = image::load_from_memory(&bytes).ok()?;
            if picture.width() > THUMB_WIDTH {
                let filter = image::imageops::FilterType::CatmullRom;
                picture = picture.resize(THUMB_WIDTH, THUMB_WIDTH, filter);
            }
            let mut png = Cursor::new(Vec::new());
            if picture.write_to(&mut png, image::ImageFormat::Png).is_ok() {
                let _ = std::fs::write(&file, png.into_inner());
            }
            picture
        }
    };
    let rgba = picture.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, &rgba))
}
