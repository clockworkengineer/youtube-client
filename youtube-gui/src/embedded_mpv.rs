//! Native Embedded MPV Theater Stage (`--wid` Win32 Child Subwindow + Cross-Platform Fallback).
//!
//! Creates a fresh dedicated `WS_CHILD` host subwindow for each embedded MPV session (destroying
//! the old `HWND` on Stop/Exit so Direct3D11/DXGI swapchain teardown never leaves stale window
//! state) and synchronizes its client-pixel position on every `egui` layout frame.

use std::sync::{Arc, Mutex};

use eframe::egui;

#[derive(Default, Debug)]
struct StageHostInner {
    parent_hwnd: isize,
    child_hwnd: isize,
    owner_thread_id: u32,
    pending_destroy: Vec<isize>,
    visible: bool,
    last_px_rect: Option<[i32; 4]>,
    last_canvas_rect: Option<egui::Rect>,
}

/// Cross-platform contract for embedding an external video surface inside the Theater Stage (LSP).
#[allow(dead_code)]
pub trait StageEmbedder: Send + Sync {
    fn set_parent_hwnd(&self, hwnd: isize);
    fn recreate_embed_wid(&self, ctx: &egui::Context, canvas_rect: egui::Rect) -> Option<i64>;
    fn destroy_child(&self);
    fn sync_frame(&self, ctx: &egui::Context, should_show: bool, canvas_rect: Option<egui::Rect>);
}

/// Thread-safe handle managing the native child video host subwindow embedded in `youtube-gui`.
#[derive(Clone, Debug, Default)]
pub struct EmbeddedStageHost {
    inner: Arc<Mutex<StageHostInner>>,
}

impl StageEmbedder for EmbeddedStageHost {
    fn set_parent_hwnd(&self, hwnd: isize) {
        EmbeddedStageHost::set_parent_hwnd(self, hwnd);
    }

    fn recreate_embed_wid(&self, ctx: &egui::Context, canvas_rect: egui::Rect) -> Option<i64> {
        EmbeddedStageHost::recreate_embed_wid(self, ctx, canvas_rect)
    }

    fn destroy_child(&self) {
        EmbeddedStageHost::destroy_child(self);
    }

    fn sync_frame(&self, ctx: &egui::Context, should_show: bool, canvas_rect: Option<egui::Rect>) {
        EmbeddedStageHost::sync_frame(self, ctx, should_show, canvas_rect);
    }
}

impl EmbeddedStageHost {
    /// Record the main application window's native Win32 `HWND` extracted from `eframe::Frame`.
    pub fn set_parent_hwnd(&self, hwnd: isize) {
        if hwnd == 0 {
            return;
        }
        if let Ok(mut guard) = self.inner.lock() {
            if guard.parent_hwnd != hwnd {
                guard.parent_hwnd = hwnd;
                #[cfg(target_os = "windows")]
                win32_host::enable_parent_clip_children(hwnd);
            }
        }
    }

    /// Remember the latest logical `egui::Rect` of the 16:9 inner stage canvas.
    pub fn set_last_canvas_rect(&self, rect: Option<egui::Rect>) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.last_canvas_rect = rect;
        }
    }

    /// Return the latest logical `egui::Rect` of the 16:9 inner stage canvas, if rendered this frame.
    pub fn last_canvas_rect(&self) -> Option<egui::Rect> {
        self.inner.lock().ok().and_then(|g| g.last_canvas_rect)
    }

    /// Destroy any previous child `HWND` and create a pristine `WS_CHILD` subwindow for a new MPV `--wid` launch.
    pub fn recreate_embed_wid(&self, ctx: &egui::Context, canvas_rect: egui::Rect) -> Option<i64> {
        #[cfg(target_os = "windows")]
        {
            let px = logical_rect_to_client_px(ctx, canvas_rect);
            let mut guard = self.inner.lock().ok()?;
            if guard.parent_hwnd == 0 {
                return None;
            }
            win32_host::enable_parent_clip_children(guard.parent_hwnd);
            for old in guard.pending_destroy.drain(..) {
                win32_host::destroy_window(old);
            }
            if guard.child_hwnd != 0 {
                win32_host::destroy_window(guard.child_hwnd);
                guard.child_hwnd = 0;
                guard.visible = false;
            }
            guard.owner_thread_id = win32_host::current_thread_id();
            guard.child_hwnd = win32_host::create_child_stage_window(
                guard.parent_hwnd,
                px[0],
                px[1],
                px[2],
                px[3],
            );
            if guard.child_hwnd != 0 {
                win32_host::position_and_show(guard.child_hwnd, px, true);
                guard.visible = true;
                guard.last_px_rect = Some(px);
                return Some(guard.child_hwnd as i64);
            }
            None
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (ctx, canvas_rect);
            None
        }
    }

    /// Immediately hide the embedded child `HWND` and destroy it safely on its owner UI thread.
    pub fn destroy_child(&self) {
        #[cfg(target_os = "windows")]
        {
            if let Ok(mut guard) = self.inner.lock() {
                if guard.child_hwnd != 0 {
                    let hwnd = guard.child_hwnd;
                    guard.child_hwnd = 0;
                    // Win32 `DestroyWindow` fails cross-thread with ERROR_ACCESS_DENIED;
                    // hide immediately (safe cross-thread) and defer destruction to the UI thread if needed.
                    win32_host::hide_window(hwnd);
                    if guard.owner_thread_id == 0
                        || win32_host::current_thread_id() == guard.owner_thread_id
                    {
                        win32_host::destroy_window(hwnd);
                    } else {
                        guard.pending_destroy.push(hwnd);
                    }
                }
                guard.visible = false;
                guard.last_px_rect = None;
            }
        }
    }

    /// Synchronize child subwindow position/size and visibility at the end of every UI frame.
    pub fn sync_frame(
        &self,
        ctx: &egui::Context,
        should_show: bool,
        canvas_rect: Option<egui::Rect>,
    ) {
        #[cfg(target_os = "windows")]
        {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            // Drain any child HWNDs queued for teardown from background Tokio worker threads
            for old in guard.pending_destroy.drain(..) {
                win32_host::destroy_window(old);
            }
            if guard.child_hwnd == 0 || !win32_host::is_valid_window(guard.child_hwnd) {
                guard.child_hwnd = 0;
                guard.visible = false;
                return;
            }
            if should_show {
                if let Some(rect) = canvas_rect {
                    let px = logical_rect_to_client_px(ctx, rect);
                    if guard.last_px_rect != Some(px) || !guard.visible {
                        win32_host::position_and_show(guard.child_hwnd, px, true);
                        guard.last_px_rect = Some(px);
                        guard.visible = true;
                    }
                    return;
                }
            }
            if guard.visible {
                win32_host::hide_window(guard.child_hwnd);
                guard.visible = false;
            }
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (ctx, should_show, canvas_rect);
        }
    }
}

/// Convert a logical `egui::Rect` into `[x, y, width, height]` physical client pixels,
/// inset by 3 logical points so the surrounding bezel border remains cleanly visible on all 4 sides.
pub fn logical_rect_to_client_px(ctx: &egui::Context, stage_rect: egui::Rect) -> [i32; 4] {
    let ppp = ctx.pixels_per_point().max(1.0);
    let inset = stage_rect.shrink(3.0);
    let x = (inset.min.x * ppp).round() as i32;
    let y = (inset.min.y * ppp).round() as i32;
    let w = (inset.width() * ppp).round().max(160.0) as i32;
    let h = (inset.height() * ppp).round().max(90.0) as i32;
    [x, y, w, h]
}

/// Fallback screen-space MPV `--geometry=WxH+X+Y` string for platforms without `--wid` parenting.
pub fn compute_theater_mpv_geometry(ctx: &egui::Context, stage_rect: egui::Rect) -> Option<String> {
    let inner_screen_pos = ctx.input(|i| {
        i.viewport().inner_rect.map(|r| r.min).or_else(|| {
            i.viewport()
                .outer_rect
                .map(|r| r.min + egui::vec2(8.0, 31.0))
        })
    })?;
    let [dx, dy, w, h] = logical_rect_to_client_px(ctx, stage_rect);
    let ppp = ctx.pixels_per_point().max(1.0);
    let x = (inner_screen_pos.x * ppp).round() as i32 + dx;
    let y = (inner_screen_pos.y * ppp).round() as i32 + dy;
    if x < -10_000 || y < -10_000 {
        return None;
    }
    Some(format!("{w}x{h}+{x}+{y}"))
}

/// Render the framed 16:9 Docked Theater Video Stage and return its inner canvas `egui::Rect` plus any action.
#[allow(clippy::too_many_arguments)]
pub fn render_docked_theater_stage(
    ui: &mut egui::Ui,
    ctx: &egui::Context,
    stage_host: &EmbeddedStageHost,
    video_id: &str,
    video_title: &str,
    is_playing_this_video: bool,
    is_paused: bool,
    is_docked_mpv: bool,
    current_pos_secs: Option<f32>,
) -> (egui::Rect, Option<crate::types::PendingAction>) {
    let mut emitted = None;
    let mut play_in_stage_clicked = false;

    let outer_avail_w = (ui.available_width() - 8.0).max(320.0);
    let outer_avail_h = ui.available_height().max(320.0);
    let target_h = (outer_avail_h * 0.44).clamp(190.0, 340.0);
    let max_canvas_w = (outer_avail_w - 24.0).clamp(288.0, 760.0);
    let canvas_w = (target_h * 16.0 / 9.0).min(max_canvas_w);
    let canvas_h = (canvas_w * 9.0 / 16.0).round();

    let mut canvas_rect = egui::Rect::NOTHING;

    egui::Frame::none()
        .fill(egui::Color32::from_rgb(16, 18, 24))
        .rounding(egui::Rounding::same(8.0))
        .outer_margin(egui::Margin::symmetric(2.0, 2.0))
        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
        .stroke(egui::Stroke::new(
            1.5_f32,
            egui::Color32::from_rgb(68, 125, 210),
        ))
        .show(ui, |ui| {
            ui.set_width((outer_avail_w - 24.0).max(288.0));

            // Stage Control Header Bar — every button works whether stopped, playing, or external
            ui.horizontal(|ui| {
                let short_title = youtube_client_lib::utils::truncate(video_title, 36);
                ui.label(
                    egui::RichText::new(format!("🎬 Theater Stage — {short_title}"))
                        .strong()
                        .size(13.0)
                        .color(egui::Color32::from_rgb(195, 215, 245)),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(
                            egui::RichText::new("✖ Close")
                                .color(egui::Color32::from_rgb(255, 130, 130)),
                        )
                        .on_hover_text("Close Docked Theater Stage")
                        .clicked()
                    {
                        emitted = Some(crate::types::PendingAction::ToggleDockedTheater);
                    }
                    if ui
                        .small_button("🪟 PiP")
                        .on_hover_text(
                            "Close stage and float video in corner Picture-in-Picture mini-window",
                        )
                        .clicked()
                    {
                        emitted = Some(crate::types::PendingAction::StreamVideoPip {
                            video_id: video_id.to_string(),
                            start_secs: current_pos_secs,
                        });
                    }
                    if ui
                        .small_button("📺 Window")
                        .on_hover_text(
                            "Close stage and open video in standalone movable MPV window",
                        )
                        .clicked()
                    {
                        emitted = Some(crate::types::PendingAction::UndockMpvToWindow {
                            video_id: video_id.to_string(),
                            start_secs: current_pos_secs,
                        });
                    }
                    if is_playing_this_video && is_docked_mpv {
                        if ui
                            .small_button(
                                egui::RichText::new("⏹ Stop")
                                    .color(egui::Color32::from_rgb(255, 145, 145)),
                            )
                            .on_hover_text("Stop stage video playback")
                            .clicked()
                        {
                            emitted = Some(crate::types::PendingAction::MpvQuit);
                        }
                        let pause_lbl = if is_paused { "▶ Resume" } else { "⏸ Pause" };
                        if ui.small_button(pause_lbl).clicked() {
                            emitted = Some(crate::types::PendingAction::MpvTogglePause);
                        }
                    } else if ui
                        .small_button(
                            egui::RichText::new("▶ Play")
                                .color(egui::Color32::from_rgb(130, 235, 155))
                                .strong(),
                        )
                        .on_hover_text("Start playing inside Theater Stage")
                        .clicked()
                    {
                        play_in_stage_clicked = true;
                    }
                });
            });

            ui.add_space(6.0);

            // Centered 16:9 Inner Video Bezel (native child HWND sits 3px inside this bezel)
            ui.vertical_centered(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(canvas_w, canvas_h), egui::Sense::hover());
                canvas_rect = rect;

                ui.painter()
                    .rect_filled(rect, 5.0, egui::Color32::from_rgb(8, 9, 12));
                ui.painter().rect_stroke(
                    rect.shrink(1.0),
                    4.5,
                    egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(55, 70, 96)),
                );

                if !(is_playing_this_video && is_docked_mpv) {
                    let status_line = if is_playing_this_video {
                        "Playing in external window — click below to move video inside this stage"
                    } else {
                        "16:9 Embedded Cinema Stage Ready"
                    };
                    ui.painter().text(
                        egui::pos2(rect.center().x, rect.center().y - 20.0),
                        egui::Align2::CENTER_CENTER,
                        status_line,
                        egui::FontId::proportional(12.5),
                        egui::Color32::from_rgb(160, 172, 192),
                    );

                    let btn_rect = egui::Rect::from_center_size(
                        egui::pos2(rect.center().x, rect.center().y + 16.0),
                        egui::vec2(204.0, 32.0),
                    );
                    let resp = ui.put(
                        btn_rect,
                        egui::Button::new(
                            egui::RichText::new("▶ Play Inside Stage")
                                .strong()
                                .color(egui::Color32::from_rgb(125, 235, 155)),
                        ),
                    );
                    if resp.clicked() {
                        play_in_stage_clicked = true;
                    }
                } else {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "⏳ Connecting stream to stage...",
                        egui::FontId::proportional(13.0),
                        egui::Color32::from_rgb(145, 160, 185),
                    );
                }
            });
        });

    if canvas_rect.is_positive() {
        stage_host.set_last_canvas_rect(Some(canvas_rect));
        if play_in_stage_clicked {
            let wid = stage_host.recreate_embed_wid(ctx, canvas_rect);
            emitted = Some(crate::types::PendingAction::StreamVideoDocked {
                video_id: video_id.to_string(),
                start_secs: current_pos_secs,
                embed_wid: wid,
                geometry: compute_theater_mpv_geometry(ctx, canvas_rect),
            });
        }
    }

    (canvas_rect, emitted)
}

#[cfg(target_os = "windows")]
#[allow(non_camel_case_types, clippy::upper_case_acronyms)]
mod win32_host {
    use std::sync::Once;

    type HWND = isize;
    type HINSTANCE = isize;
    type HMENU = isize;
    type HICON = isize;
    type HCURSOR = isize;
    type HBRUSH = isize;
    type LPCWSTR = *const u16;
    type LPVOID = *const core::ffi::c_void;
    type DWORD = u32;
    type UINT = u32;
    type BOOL = i32;
    type WPARAM = usize;
    type LPARAM = isize;
    type LRESULT = isize;
    type LONG_PTR = isize;

    const GWL_STYLE: i32 = -16;
    const WS_CHILD: DWORD = 0x4000_0000;
    const WS_CLIPSIBLINGS: DWORD = 0x0400_0000;
    const WS_CLIPCHILDREN: DWORD = 0x0200_0000;

    const SW_HIDE: i32 = 0;
    const SW_SHOWNOACTIVATE: i32 = 4;

    const SWP_NOACTIVATE: UINT = 0x0010;
    const BLACK_BRUSH: i32 = 4;

    #[repr(C)]
    struct WNDCLASSEXW {
        cb_size: UINT,
        style: UINT,
        lpfn_wnd_proc: unsafe extern "system" fn(HWND, UINT, WPARAM, LPARAM) -> LRESULT,
        cb_cls_extra: i32,
        cb_wnd_extra: i32,
        h_instance: HINSTANCE,
        h_icon: HICON,
        h_cursor: HCURSOR,
        hbr_background: HBRUSH,
        lpsz_menu_name: LPCWSTR,
        lpsz_class_name: LPCWSTR,
        h_icon_sm: HICON,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn DefWindowProcW(hWnd: HWND, Msg: UINT, wParam: WPARAM, lParam: LPARAM) -> LRESULT;
        fn RegisterClassExW(lpwcx: *const WNDCLASSEXW) -> u16;
        fn GetWindowLongPtrW(hWnd: HWND, nIndex: i32) -> LONG_PTR;
        fn SetWindowLongPtrW(hWnd: HWND, nIndex: i32, dwNewLong: LONG_PTR) -> LONG_PTR;
        fn CreateWindowExW(
            dwExStyle: DWORD,
            lpClassName: LPCWSTR,
            lpWindowName: LPCWSTR,
            dwStyle: DWORD,
            X: i32,
            Y: i32,
            nWidth: i32,
            nHeight: i32,
            hWndParent: HWND,
            hMenu: HMENU,
            hInstance: HINSTANCE,
            lpParam: LPVOID,
        ) -> HWND;
        fn SetWindowPos(
            hWnd: HWND,
            hWndInsertAfter: HWND,
            X: i32,
            Y: i32,
            cx: i32,
            cy: i32,
            uFlags: UINT,
        ) -> BOOL;
        fn ShowWindow(hWnd: HWND, nCmdShow: i32) -> BOOL;
        fn DestroyWindow(hWnd: HWND) -> BOOL;
        fn IsWindow(hWnd: HWND) -> BOOL;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn GetStockObject(i: i32) -> HBRUSH;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(lpModuleName: LPCWSTR) -> HINSTANCE;
        fn GetCurrentThreadId() -> DWORD;
    }

    pub fn current_thread_id() -> u32 {
        unsafe { GetCurrentThreadId() }
    }

    fn wide_null(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn enable_parent_clip_children(parent_hwnd: HWND) {
        if parent_hwnd == 0 {
            return;
        }
        unsafe {
            let style = GetWindowLongPtrW(parent_hwnd, GWL_STYLE);
            if (style as DWORD & WS_CLIPCHILDREN) == 0 {
                SetWindowLongPtrW(
                    parent_hwnd,
                    GWL_STYLE,
                    style | (WS_CLIPCHILDREN as LONG_PTR),
                );
            }
        }
    }

    pub fn is_valid_window(hwnd: HWND) -> bool {
        hwnd != 0 && unsafe { IsWindow(hwnd) != 0 }
    }

    pub fn create_child_stage_window(parent_hwnd: HWND, x: i32, y: i32, w: i32, h: i32) -> HWND {
        static REGISTER_ONCE: Once = Once::new();
        let class_name = wide_null("YtcMpvStageHost");
        unsafe {
            let hinst = GetModuleHandleW(core::ptr::null());
            REGISTER_ONCE.call_once(|| {
                let wc = WNDCLASSEXW {
                    cb_size: core::mem::size_of::<WNDCLASSEXW>() as UINT,
                    style: 0,
                    lpfn_wnd_proc: DefWindowProcW,
                    cb_cls_extra: 0,
                    cb_wnd_extra: 0,
                    h_instance: hinst,
                    h_icon: 0,
                    h_cursor: 0,
                    hbr_background: GetStockObject(BLACK_BRUSH),
                    lpsz_menu_name: core::ptr::null(),
                    lpsz_class_name: class_name.as_ptr(),
                    h_icon_sm: 0,
                };
                let _ = RegisterClassExW(&wc);
            });

            let empty = [0u16];
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_CLIPSIBLINGS | WS_CLIPCHILDREN,
                x,
                y,
                w.max(160),
                h.max(90),
                parent_hwnd,
                0,
                hinst,
                core::ptr::null(),
            )
        }
    }

    pub fn position_and_show(hwnd: HWND, px: [i32; 4], show: bool) {
        if hwnd == 0 {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                0, // HWND_TOP — always keep active stage above any sibling windows
                px[0],
                px[1],
                px[2].max(160),
                px[3].max(90),
                SWP_NOACTIVATE,
            );
            if show {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
    }

    pub fn hide_window(hwnd: HWND) {
        if hwnd != 0 {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    pub fn destroy_window(hwnd: HWND) {
        if hwnd != 0 {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_docked_theater_stage_fits_cleanly_within_narrow_and_standard_viewports() {
        let host = EmbeddedStageHost::default();
        for (w, h) in [(780.0_f32, 560.0_f32), (1180.0_f32, 760.0_f32)] {
            let ctx = egui::Context::default();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            let mut canvas = egui::Rect::NOTHING;
            let _ = ctx.run(
                egui::RawInput {
                    screen_rect: Some(screen),
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let (rect, _) = render_docked_theater_stage(
                            ui,
                            ctx,
                            &host,
                            "dQw4w9WgXcQ",
                            "A Very Long Video Title That Previously Overflowed The Stage Border On Both Sides Without Truncation",
                            false,
                            false,
                            false,
                            None,
                        );
                        canvas = rect;
                    });
                },
            );
            assert!(canvas.is_positive());
            assert!(
                canvas.left() >= 8.0 && canvas.right() <= w - 8.0,
                "Stage canvas ({canvas:?}) must have clean inset margins inside viewport width {w}"
            );
            assert!(
                canvas.height() <= h * 0.55,
                "Stage canvas height ({}) must leave room for video controls in viewport height {h}",
                canvas.height()
            );
            let ratio = canvas.width() / canvas.height();
            assert!(
                (ratio - (16.0 / 9.0)).abs() < 0.05,
                "Stage canvas should preserve 16:9 aspect ratio (got {ratio})"
            );
        }
    }

    fn find_text_in_shape(shape: &egui::Shape, needle: &str) -> Option<egui::Pos2> {
        match shape {
            egui::Shape::Text(ts) if ts.galley.text().contains(needle) => {
                let sz = ts.galley.size();
                Some(egui::pos2(ts.pos.x + sz.x * 0.5, ts.pos.y + sz.y * 0.5))
            }
            egui::Shape::Vec(children) => {
                children.iter().find_map(|c| find_text_in_shape(c, needle))
            }
            _ => None,
        }
    }

    fn find_text_center(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<egui::Pos2> {
        shapes
            .iter()
            .find_map(|cs| find_text_in_shape(&cs.shape, needle))
    }

    fn click_stage_button(
        label: &str,
        is_playing_this_video: bool,
        is_paused: bool,
        is_docked_mpv: bool,
    ) -> Option<crate::types::PendingAction> {
        let host = EmbeddedStageHost::default();
        let ctx = egui::Context::default();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1180.0, 760.0));

        // Frame 1: layout pass to discover exact button position
        let out = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = render_docked_theater_stage(
                        ui,
                        ctx,
                        &host,
                        "dQw4w9WgXcQ",
                        "Stage Button Test",
                        is_playing_this_video,
                        is_paused,
                        is_docked_mpv,
                        Some(42.0),
                    );
                });
            },
        );
        let pos = find_text_center(&out.shapes, label)
            .unwrap_or_else(|| panic!("Button '{label}' not rendered in Theater Stage"));

        // Frame 2: pointer press
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let _ = render_docked_theater_stage(
                        ui,
                        ctx,
                        &host,
                        "dQw4w9WgXcQ",
                        "Stage Button Test",
                        is_playing_this_video,
                        is_paused,
                        is_docked_mpv,
                        Some(42.0),
                    );
                });
            },
        );

        // Frame 3: pointer release triggers `.clicked()`
        let mut emitted = None;
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (_, act) = render_docked_theater_stage(
                        ui,
                        ctx,
                        &host,
                        "dQw4w9WgXcQ",
                        "Stage Button Test",
                        is_playing_this_video,
                        is_paused,
                        is_docked_mpv,
                        Some(42.0),
                    );
                    emitted = act;
                });
            },
        );
        emitted
    }

    #[test]
    fn test_stage_header_buttons_emit_actions_in_idle_and_playing_states() {
        assert!(matches!(
            click_stage_button("✖ Close", false, false, false),
            Some(crate::types::PendingAction::ToggleDockedTheater)
        ));
        assert!(matches!(
            click_stage_button("🪟 PiP", false, false, false),
            Some(crate::types::PendingAction::StreamVideoPip { ref video_id, start_secs: Some(s) })
                if video_id == "dQw4w9WgXcQ" && (s - 42.0).abs() < 0.01
        ));
        assert!(matches!(
            click_stage_button("📺 Window", false, false, false),
            Some(crate::types::PendingAction::UndockMpvToWindow { ref video_id, start_secs: Some(s) })
                if video_id == "dQw4w9WgXcQ" && (s - 42.0).abs() < 0.01
        ));
        assert!(matches!(
            click_stage_button("▶ Play", false, false, false),
            Some(crate::types::PendingAction::StreamVideoDocked { ref video_id, .. })
                if video_id == "dQw4w9WgXcQ"
        ));
        assert!(matches!(
            click_stage_button("⏸ Pause", true, false, true),
            Some(crate::types::PendingAction::MpvTogglePause)
        ));
        assert!(matches!(
            click_stage_button("▶ Resume", true, true, true),
            Some(crate::types::PendingAction::MpvTogglePause)
        ));
        assert!(matches!(
            click_stage_button("⏹ Stop", true, false, true),
            Some(crate::types::PendingAction::MpvQuit)
        ));
    }
}
