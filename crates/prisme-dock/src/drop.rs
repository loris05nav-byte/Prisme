//! Cible de glisser-déposer du dock (OLE). Elle sert à deux choses : savoir qu'un vrai
//! glisser-déposer de Windows passe au-dessus du dock (fichier, image, lien…) et non un simple
//! clic maintenu (sélection de texte, fenêtre déplacée), et recevoir les fichiers déposés.

use std::cell::Cell;
use windows::Win32::{
    Foundation::{HWND, POINT, POINTL},
    Graphics::Gdi::ScreenToClient,
    System::{
        Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL},
        Ole::{CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget, IDropTarget_Impl, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop},
        SystemServices::MODIFIERKEYS_FLAGS,
    },
    UI::Shell::{DragQueryFileW, HDROP},
};
use windows::core::{Ref, Result, implement};

thread_local! {
    static ACTIVE: Cell<bool> = const { Cell::new(false) };
}

/// Un glisser-déposer de Windows est au-dessus d'un dock.
pub fn active() -> bool {
    ACTIVE.with(|a| a.get())
}

pub fn register(hwnd: HWND) {
    let target: IDropTarget = Target { hwnd: hwnd.0 as isize, files: Cell::new(false) }.into();
    unsafe {
        let _ = RegisterDragDrop(hwnd, &target);
    }
}

pub fn revoke(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
    ACTIVE.with(|a| a.set(false));
}

#[implement(IDropTarget)]
struct Target {
    hwnd: isize,
    /// Le glisser en cours porte des fichiers (on peut les déposer sur le dock).
    files: Cell<bool>,
}

fn format() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

fn has_files(data: &IDataObject) -> bool {
    unsafe { data.QueryGetData(&format()).is_ok() }
}

fn files(data: &IDataObject) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(mut med) = data.GetData(&format()) else { return out };
        let drop = HDROP(med.u.hGlobal.0);
        let n = DragQueryFileW(drop, u32::MAX, None);
        for k in 0..n {
            let mut buf = [0u16; 1024];
            let len = DragQueryFileW(drop, k, Some(&mut buf)) as usize;
            out.push(String::from_utf16_lossy(&buf[..len]));
        }
        ReleaseStgMedium(&mut med);
    }
    out
}

/// Effet proposé : copie (ou lien) des fichiers si la source l'autorise, rien sinon.
fn effect(files: bool, allowed: *mut DROPEFFECT) {
    if allowed.is_null() {
        return;
    }
    unsafe {
        let a = (*allowed).0;
        *allowed = if !files {
            DROPEFFECT_NONE
        } else if a & DROPEFFECT_COPY.0 != 0 {
            DROPEFFECT_COPY
        } else if a & DROPEFFECT_LINK.0 != 0 {
            DROPEFFECT_LINK
        } else {
            DROPEFFECT_NONE
        };
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, _: &POINTL, eff: *mut DROPEFFECT) -> Result<()> {
        ACTIVE.with(|a| a.set(true));
        self.files.set(data.as_ref().is_some_and(has_files));
        effect(self.files.get(), eff);
        Ok(())
    }

    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, _: &POINTL, eff: *mut DROPEFFECT) -> Result<()> {
        effect(self.files.get(), eff);
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        ACTIVE.with(|a| a.set(false));
        Ok(())
    }

    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, eff: *mut DROPEFFECT) -> Result<()> {
        ACTIVE.with(|a| a.set(false));
        let list = data.as_ref().map(files).unwrap_or_default();
        effect(!list.is_empty(), eff);
        if !list.is_empty() {
            let hwnd = HWND(self.hwnd as _);
            let mut c = POINT { x: pt.x, y: pt.y };
            unsafe {
                let _ = ScreenToClient(hwnd, &mut c);
            }
            crate::app::dropped(hwnd, list, c.x, c.y);
        }
        Ok(())
    }
}
