#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod design;
mod forms;
#[cfg(test)]
mod graphics;
mod library;
mod model;
mod motion;
mod platform;
mod scan;
mod scan_card;
mod store;
#[cfg(test)]
mod tests;
mod update;

use anyhow::{Context, Result};

fn start() -> Result<()> {
    let local = std::env::var_os("LOCALAPPDATA").context("Windows LocalAppData is unavailable")?;
    let (store, catalog, notice) = store::Store::open(std::path::Path::new(&local))?;
    let mut options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title(concat!(
                "Engine Project Launcher  v",
                env!("CARGO_PKG_VERSION")
            ))
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!(
                "../assets/launcher.png"
            ))?)
            .with_inner_size([1270., 720.])
            .with_min_inner_size([920., 570.]),
        centered: true,
        vsync: true,
        ..Default::default()
    };
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        setup.instance_descriptor.backends = wgpu::Backends::DX12;
        setup.power_preference = wgpu::PowerPreference::LowPower;
    }
    let launcher = std::env::current_exe()?;
    eframe::run_native(
        "Engine Project Launcher",
        options,
        Box::new(move |cc| {
            Ok(Box::new(app::Launcher::new(
                &cc.egui_ctx,
                store,
                catalog,
                notice,
            )))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    if update::RESTART.load(std::sync::atomic::Ordering::SeqCst) {
        std::process::Command::new(launcher).spawn()?;
    }
    Ok(())
}
fn main() {
    if let Err(error) = start() {
        rfd::MessageDialog::new()
            .set_title("Engine Project Launcher")
            .set_level(rfd::MessageLevel::Error)
            .set_description(format!("{error:#}"))
            .show();
    }
}
