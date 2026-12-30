//! Background video uses a private MFPlay view. Never publish this HWND to
//! the music controls. Only local files and always muted before Play.
use super::*;
pub(crate) struct Media;
impl Media {
    pub(crate) fn init() -> Option<Self> {
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) }.ok()?;
        Some(Self)
    }
}
impl Drop for Media {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}
unsafe extern "system" fn wallpaper_view(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => unsafe { DefWindowProcW(h, msg, w, l) },
    }
}
fn crop(width: i32, height: i32, aspect: f32) -> (i32, i32, i32, i32) {
    let ratio = aspect.clamp(0.1, 10.);
    let w = width.max((height as f32 * ratio).ceil() as i32);
    let h = height.max((width as f32 / ratio).ceil() as i32);
    ((width - w) / 2, (height - h) / 2, w, h)
}

pub(crate) struct Movie {
    playback: Playback,
    parent: HWND,
    started: Instant,
    pub(crate) ready: bool,
    pub(crate) cycles: u32,
    playing: bool,
    warm: Option<Instant>,
    failed: bool,
}
impl Movie {
    pub(crate) fn open(file: &Path, parent: HWND) -> Option<Self> {
        let module = HINSTANCE(unsafe { GetModuleHandleW(None) }.ok()?.0);
        let class = WNDCLASSW {
            lpfnWndProc: Some(wallpaper_view),
            hInstance: module,
            lpszClassName: VIEW,
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&class);
        }
        let playback = Playback::begin(file, parent).ok()?;
        Some(Self {
            playback,
            parent,
            started: Instant::now(),
            ready: false,
            cycles: 0,
            playing: false,
            warm: None,
            failed: false,
        })
    }
    fn begin(&mut self) -> Option<()> {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.parent, &mut r) }.ok()?;
        let aspect = self
            .playback
            .aspect()
            .or_else(|| self.playback.size().map(|s| s.cx as f32 / s.cy as f32))?;
        let (x, y, w, h) = crop(r.right, r.bottom, aspect);
        unsafe {
            SetWindowPos(
                self.playback.surface.0,
                Some(HWND_TOP),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
        .ok()?;
        // A failed audio query is not proof of silence. Require a positive
        // response before playback, without requiring an audio track.
        unsafe {
            let player = &self.playback.player;
            let item = player.GetMediaItem().ok()?;
            let mut present = BOOL(0);
            let mut enabled = BOOL(0);
            item.HasAudio(Some(&raw mut present), Some(&raw mut enabled))
                .ok()?;
            if present.as_bool() && enabled.as_bool() {
                player.SetVolume(0.).ok()?;
                player.SetMute(true).ok()?;
                if !player.GetMute().ok()?.as_bool() || player.GetVolume().ok()? > 0. {
                    return None;
                }
            }
            player.Play().ok()?;
        }
        self.playing = true;
        self.warm = Some(Instant::now());
        Some(())
    }
    pub(crate) fn receive(&mut self, m: &MSG) -> bool {
        if m.message == WM_PAINT && m.hwnd == self.playback.surface.0 {
            self.playback.paint();
        }
        if m.hwnd != self.parent
            || m.message != MEDIA
            || (m.wParam.0 & !0xffff) != self.playback.generation
        {
            return false;
        }
        match MFP_EVENT_TYPE((m.wParam.0 & 0xffff) as i32) {
            MFP_EVENT_TYPE_MEDIAITEM_SET => self.failed = self.begin().is_none(),
            MFP_EVENT_TYPE_PLAYBACK_ENDED => {
                self.cycles = self.cycles.saturating_add(1);
                self.failed = self.playback.seek(0.).is_err();
                self.playing = false;
            }
            MFP_EVENT_TYPE_POSITION_SET | MFP_EVENT_TYPE_PLAY | MFP_EVENT_TYPE_PAUSE
                if m.lParam.0 < 0 =>
            {
                self.failed = true
            }
            MFP_EVENT_TYPE_ERROR => self.failed = true,
            _ => {}
        }
        true
    }
    pub(crate) fn advance(&mut self, animate: bool) -> bool {
        if self.failed {
            return false;
        }
        if !self.ready {
            if self.started.elapsed() > Duration::from_secs(TIMEOUT) {
                return false;
            }
            if self
                .warm
                .is_some_and(|s| s.elapsed() >= Duration::from_millis(115))
                && self.playback.position().is_some_and(|v| v > 0.)
            {
                self.ready = true;
                self.playback.paint();
            } else {
                return true;
            }
        }
        if self.playing != animate {
            let r = unsafe {
                if animate {
                    self.playback.player.Play()
                } else {
                    self.playback.player.Pause()
                }
            };
            if r.is_err() {
                return false;
            }
            self.playing = animate;
        }
        true
    }
    pub(crate) fn paint(&self) {
        self.playback.paint();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Uses a local test fixture and a hidden HWND, never the active desktop."]
    fn muted_loop_in_a_hidden_window() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/motion.mp4")
            .canonicalize()
            .unwrap();
        let _runtime = Runtime::init().unwrap();
        let screen = crate::shell::Screen {
            width: 640,
            height: 360,
            dpi: 1.,
            ..Default::default()
        };
        let h = crate::host(screen, true).unwrap();
        unsafe {
            SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA).unwrap();
        }
        let mut movie = Movie::open(&path, h).unwrap();
        let frame = |movie: &mut Movie, active: bool| {
            let mut msg = MSG::default();
            for _ in 0..96 {
                if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
                    break;
                }
                if !movie.receive(&msg) {
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
            assert!(movie.advance(active));
            assert_ne!(unsafe { GetForegroundWindow() }, h);
            assert!(!unsafe { IsWindowVisible(h) }.as_bool());
            std::thread::sleep(Duration::from_millis(12));
        };
        let start = Instant::now();
        while !movie.ready && start.elapsed() < Duration::from_secs(8) {
            frame(&mut movie, true);
        }
        assert!(movie.ready);
        let muted = unsafe { movie.playback.player.GetMute() }
            .unwrap()
            .as_bool();
        let level = unsafe { movie.playback.player.GetVolume() }.unwrap();
        println!(
            "wallpaper_video_ms={} muted={muted} volume={level}",
            start.elapsed().as_millis()
        );
        assert!(muted && level == 0.);
        for _ in 0..16 {
            frame(&mut movie, false);
        }
        let paused = movie.playback.position().unwrap();
        for _ in 0..16 {
            frame(&mut movie, false);
        }
        assert!((movie.playback.position().unwrap() - paused).abs() < 0.03);
        for _ in 0..22 {
            frame(&mut movie, true);
        }
        assert!(movie.playback.position().unwrap() > paused + 0.07);
        let end = movie.playback.duration();
        assert!(end > 1.);
        movie.playback.seek(end - 0.42).unwrap();
        let start = Instant::now();
        while movie.cycles == 0 && start.elapsed() < Duration::from_secs(5) {
            frame(&mut movie, true);
        }
        for _ in 0..25 {
            frame(&mut movie, true);
        }
        let position = movie.playback.position().unwrap();
        println!(
            "wallpaper_loops={} after_loop={position} pause_resume=ok",
            movie.cycles
        );
        assert!(movie.cycles > 0 && position > 0. && position < end - 0.5);
        assert!(
            unsafe { movie.playback.player.GetMute() }
                .unwrap()
                .as_bool()
        );
        drop(movie);
        unsafe {
            DestroyWindow(h).unwrap();
        }
    }
    #[test]
    fn covers_the_display_without_stretching_or_bars() {
        for (w, h) in [(1920, 1080), (3840, 2160), (1440, 2560), (3440, 1440)] {
            for aspect in [16. / 9., 4. / 3., 9. / 16., 2.39] {
                let (x, y, vw, vh) = crop(w, h, aspect);
                assert!(x <= 0 && y <= 0 && x + vw >= w && y + vh >= h);
                assert!(vw == w || vh == h);
                assert!((vw as f32 / vh as f32 - aspect).abs() < 0.002);
            }
        }
    }
}
