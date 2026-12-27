//! Prova dell'interfaccia sul PC senza finestra (solo con la feature `desktop`).
//!
//!   TAB3_OFFSCREEN=1280x800 tab3-gui config.toml
//!
//! Disegna in memoria con il renderer software. Le immagini si ottengono come sul tablet (file
//! `shot.request`, vedi main.rs); i tocchi si simulano scrivendo "x y" nel file `tap` accanto.

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{LogicalPosition, PhysicalSize, PlatformError};
use std::rc::Rc;
use std::time::{Duration, Instant};

struct Offscreen {
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
}

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }

    fn run_event_loop(&self) -> Result<(), PlatformError> {
        let tap = crate::cache_dir().join("tap");
        loop {
            slint::platform::update_timers_and_animations();
            if let Ok(text) = std::fs::read_to_string(&tap) {
                let _ = std::fs::remove_file(&tap);
                let v: Vec<f32> = text.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                if let [x, y] = v[..] {
                    let position = LogicalPosition::new(x, y);
                    let button = PointerEventButton::Left;
                    self.window.dispatch_event(WindowEvent::PointerMoved { position });
                    self.window.dispatch_event(WindowEvent::PointerPressed { position, button });
                    self.window.dispatch_event(WindowEvent::PointerReleased { position, button });
                    self.window.dispatch_event(WindowEvent::PointerExited);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

pub fn install(size: &str) {
    let (w, h) = size.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).unwrap_or((1280, 800));
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    window.set_size(PhysicalSize::new(w, h));
    slint::platform::set_platform(Box::new(Offscreen { window, start: Instant::now() })).expect("piattaforma di prova");
}
