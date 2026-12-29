mod applications;
mod database;
mod discovery;
mod installations;
mod installers;
mod runtime_operations;
mod validation;

pub use applications::{
    Application, ApplicationArchitecture, InstallationType, NewApplication,
};
pub use database::{ManagerDb, ManagerError};
pub use discovery::{
    DiscoveryReport, ExternalWineApplication, ExternalWineDiscoveryReport,
    scan_flatpak_wine_applications,
};
pub use installations::{InstallationOperation, ManagedPrefix};
pub use installers::{InstallerInspection, inspect_installer, verify_inspection};
pub use runtime_operations::RuntimeOperation;
