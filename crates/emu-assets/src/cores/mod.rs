//! Core manager (ADR 0013, docs/design/v1.0-cores.md): buildbot index and `.info` files, install / update /
//! remove / rollback under `<data>/cores/<os>-<arch>/`, integrity, core choice per system, firmware checks.

mod archive;
mod firmware;
mod id;
mod index;
mod info;
mod manager;
mod platform;
mod ps1_bios;
mod select;

pub use archive::{ArchiveError, ExtractLimits, extract_core, read_info_bundle};
pub use firmware::{
    AdviceFile, AdviceNeed, EnhancementKind, FirmwareAdvice, FirmwareCheck, FirmwareEnhancement,
    FirmwareError, FirmwareState, FirmwareStatus, KnownFirmware, MAX_FIRMWARE_SIZE,
    check_core_firmware, check_firmware, check_required, firmware_advice,
    firmware_advice_from_info, firmware_enhancements,
};
pub use id::CoreId;
pub use index::{BuildDate, MAX_INDEX_ENTRIES, RemoteCore, parse_index_extended};
pub(crate) use info::is_safe_relative_path;
pub use info::{
    CoreInfo, FirmwareHash, FirmwareSpec, HwApi, HwApiKind, InfoError, MAX_INFO_SIZE, RenderNeed,
    parse_info, parse_required_hw_api,
};
pub use manager::{
    BuildbotSource, CATALOG_MAX_AGE, CoreDirs, CoreError, CoreManager, CoreUpdate,
    DOWNLOAD_ATTEMPTS, InstalledCore, MAX_CORE_ZIP_BYTES, MAX_INDEX_BYTES, MAX_INFO_BUNDLE_BYTES,
    Origin, RemoteCatalog,
};
pub use platform::Platform;
pub(crate) use ps1_bios::lookup as ps1_lookup;
pub use ps1_bios::{
    PS1_BIOS, Ps1Bios, Ps1Region, ps1_bios_for_md5, ps1_region_for_name, ps1_wrong_region,
};
pub use select::{
    AddedCoreFacts, AddedInput, AddedMachine, BuiltinFirmware, CoreActions, CoreChoice,
    CoreMediaPolicy, CorePreferences, FirmwareFallback, FirmwareVariant, FolderPolicy,
    LayoutOption, M3uLaunchPref, MultiDiscPref, OptionalFirmware, PadDevices, PortDevice,
    Pretested, RequiredFirmware, SaveScopePref, choose_core,
};
