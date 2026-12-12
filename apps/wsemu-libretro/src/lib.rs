//! wsemu as a dual-export core library: `forge-libretro` (`retro_*`) and `forge-c` (`emuforge_*`).

use std::path::Path;

use forge_c::{Assets, Identity};
use wsemu_core::Header;

fn identify(path: &Path) -> Result<Identity, String> {
    let bytes = forge_c::forge_app::files::read_game(path, wsemu::EMULATOR.files)?;
    let id = forge_c::forge_app::files::game_id(&bytes);
    let header = Header::parse(&bytes).ok();
    Ok(Identity {
        id,
        serial: header.map(|h| format!("{:02X}-{:02X}", h.publisher_id, h.game_id)),
        version: header.map(|h| h.revision.to_string()),
        ..Identity::default()
    })
}

const ASSETS: Assets = Assets {
    system_id: "wonderswan",
    system_name: "WonderSwan / WonderSwan Color",
    controller_svg: Some(include_str!("../../../assets/controller/wsemu-controller.svg")),
    controller_layout: Some(include_str!("../../../assets/controller/wsemu-layout.toml")),
    icon_png: Some(include_bytes!("../../../packaging/linux/wsemu.png")),
    license: "MPL-2.0",
    repository: "emuforge/wsemu",
    identify: Some(identify),
};

forge_libretro::export!(wsemu::CORE);
forge_c::export!(wsemu::CORE, ASSETS);
