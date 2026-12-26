//! 動いているプロセスの一覧。

use std::path::Path;

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub struct Process {
    /// 小文字に揃えたパス。保護されたプロセスでは読めない。
    pub exe: Option<String>,
    pub name: String,
}

pub fn list_processes(system: &mut System) -> Vec<Process> {
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
    );
    system
        .processes()
        .values()
        .map(|process| Process {
            exe: process.exe().map(normalize),
            name: process.name().to_string_lossy().to_lowercase(),
        })
        .collect()
}

/// パスを比べられる形に揃える。
pub fn normalize(path: &Path) -> String {
    path.to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}
