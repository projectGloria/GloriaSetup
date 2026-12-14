//! `--screenshot <dir>`: renders every screen in every language to `<dir>/<lang>/<page>.png` on a WIC bitmap, with no
//! window, so CI and reviewers get the same pixels.

use std::path::Path;

use windows::core::{Interface, Result};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;

use crate::app::{Act, App, Page, PAGE_IDS};
use crate::gfx::{save_png, Gfx, Painter, Res};
use crate::i18n::LANGS;
use crate::ui::{self, Input, H, W};

/// Extra states beyond the mockup pages.
pub const EXTRA_IDS: [&str; 5] = ["update-waiting", "update-stuck", "welcome-link-hover", "uninstall-wipe", "uninstall-done-wipe"];

/// Renders one screen to a PNG at `scale` (1 = 96 DPI).
pub fn render(g: &Gfx, app: &App, inp: Input, scale: f32, path: &Path) -> Result<()> {
    unsafe {
        let (pw, ph) = ((W * scale).round() as u32, (H * scale).round() as u32);
        let bmp = g.wic.CreateBitmap(pw, ph, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0 * scale,
            dpiY: 96.0 * scale,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = g.d2d.CreateWicBitmapRenderTarget(&bmp, &props)?;
        let dc: ID2D1DeviceContext = rt.cast()?;
        let mut res = Res::default();
        rt.BeginDraw();
        {
            let mut p = Painter::new(g, dc, &mut res, scale)?;
            // `now` is far past every animation start, so pages and modals are fully in.
            let frame = ui::draw(&mut p, app, inp, 10.0);
            #[cfg(test)]
            for hit in frame.hits.iter().filter(|hit| hit.enabled && hit.act != Act::Noop) {
                let r = hit.r;
                assert!(r.w > 0.0 && r.h > 0.0 && r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= W && r.y + r.h <= H,
                    "control outside preview on {:?}: {:?}", app.page, hit);
            }
            drop(frame);
        }
        rt.EndDraw(None, None)?;
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        save_png(&g.wic, &bmp, path)
    }
}

/// Writes every page in every language. `make` builds a fresh preview `App` for a language.
pub fn all(dir: &Path, scale: f32, mut make: impl FnMut(&str) -> App) -> Result<usize> {
    let mut n = 0;
    for lang in LANGS {
        let g = Gfx::new(lang)?;
        for id in PAGE_IDS.iter().chain(EXTRA_IDS.iter()) {
            let mut app = make(lang);
            // `welcome-link-hover`: the welcome page with the pointer over the footer's GitHub link.
            let hover = *id == "welcome-link-hover";
            app.preview_page(if hover { "welcome" } else { id });
            let mut inp = Input::default();
            if hover {
                inp.hover = Some(Act::OpenWebsite);
                inp.link = 1.0;
            }
            app.page_t0 = -10.0;
            app.modal_t0 = -10.0;
            if matches!(app.page, Page::Progress | Page::UninstallProgress) {
                app.freeze_progress(62.0);
            }
            render(&g, &app, inp, scale, &dir.join(lang).join(format!("{id}.png")))?;
            n += 1;
        }
    }
    Ok(n)
}

#[test]
fn localized_controls_at_high_dpi() {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap(); }
    let dir = std::env::temp_dir().join(format!("GloriaSetup-preview-{}", crate::sys::rand_suffix()));
    std::fs::create_dir(&dir).unwrap();
    let count = all(&dir, 1.5, |lang| {
        let g = Gfx::new(lang).unwrap();
        let info = crate::preview_info(crate::RuntimeManifest::sample(), crate::load_icon(&g,None).unwrap());
        let strings = crate::strings(lang, &info);
        App::new(info, strings, true)
    }).unwrap();
    assert_eq!(count, LANGS.len() * (PAGE_IDS.len() + EXTRA_IDS.len()));
    std::fs::remove_dir_all(dir).unwrap();
    unsafe { CoUninitialize(); }
}
