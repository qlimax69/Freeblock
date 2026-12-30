//! Pestañas Archivos y Duplicados: estado, barra de botones, filas y clics.
use crate::lang::{self, t, tf};
use crate::scan::{self, File};
use crate::system::bytes_text;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

pub const MINIMUMS: [u64; 4] = [50, 100, 500, 1024];

#[derive(Clone, Copy, PartialEq)]
pub enum Button {
    Scan,
    Where,
    Minimum,
    Category,
    Order,
    FindCopies,
    MarkCopies,
    Recycle,
    Folders,
}

#[derive(Clone, Copy)]
pub enum Row {
    File(usize),
    Group(usize),
    Copy(usize, usize),
    Folder(usize),
}

pub struct State {
    pub files: Option<Vec<File>>,
    /// Carpetas pesadas del último análisis, y si se están viendo en vez de los archivos.
    pub folders: Vec<scan::Folder>,
    pub show_folders: bool,
    pub copies: Option<Vec<Vec<File>>>,
    pub rows: Vec<Row>,
    pub marked: HashSet<PathBuf>,
    pub marked_copies: HashSet<PathBuf>,
    /// 0 = tus carpetas; 1.. = un disco.
    pub place: usize,
    pub drives: Vec<PathBuf>,
    pub minimum: usize,
    pub category: Option<&'static str>,
    pub order: usize,
    /// Trabajo en marcha: ponerlo a true lo detiene.
    pub working: Option<Arc<AtomicBool>>,
    pub progress: Arc<Mutex<String>>,
    pub message: String,
}

impl State {
    pub fn new() -> State {
        State {
            files: None,
            folders: Vec::new(),
            show_folders: false,
            copies: None,
            rows: Vec::new(),
            marked: HashSet::new(),
            marked_copies: HashSet::new(),
            place: 0,
            drives: scan::drives(),
            minimum: 0,
            category: None,
            order: 0,
            working: None,
            progress: Arc::default(),
            message: String::new(),
        }
    }

    pub fn rebuild(&mut self, duplicates: bool, query: &str) {
        let q = query.to_lowercase();
        let matches = |f: &File| f.path.to_string_lossy().to_lowercase().contains(&q);
        self.rows.clear();
        if duplicates {
            for (g, group) in self.copies.iter().flatten().enumerate() {
                if group.iter().any(matches) {
                    self.rows.push(Row::Group(g));
                    self.rows.extend((0..group.len()).map(|i| Row::Copy(g, i)));
                }
            }
            return;
        }
        if self.show_folders {
            let found = self.folders.iter().enumerate().filter(|(_, f)| f.path.to_string_lossy().to_lowercase().contains(&q));
            self.rows = found.map(|(i, _)| Row::Folder(i)).collect();
            return;
        }
        let Some(files) = &self.files else { return };
        let mut shown: Vec<usize> = (0..files.len())
            .filter(|&i| self.category.is_none_or(|c| files[i].category == c) && matches(&files[i]))
            .collect();
        match self.order {
            1 => shown.sort_by(|&a, &b| files[a].date.cmp(&files[b].date)),
            2 => shown.sort_by(|&a, &b| files[b].date.cmp(&files[a].date)),
            3 => shown.sort_by_cached_key(|&i| files[i].name().to_lowercase()),
            _ => {} // ya vienen por tamaño
        }
        self.rows = shown.into_iter().map(Row::File).collect();
    }

    pub fn file(&self, row: Row) -> Option<&File> {
        match row {
            Row::File(i) => self.files.as_ref()?.get(i),
            Row::Copy(g, i) => self.copies.as_ref()?.get(g)?.get(i),
            Row::Group(_) | Row::Folder(_) => None,
        }
    }

    pub fn toggle(&mut self, position: usize, duplicates: bool) {
        let Some(&row) = self.rows.get(position) else { return };
        let Some(file) = self.file(row) else { return };
        if let Some(owner) = &file.owner {
            self.message = tf!("Es parte de {owner}: desinstálalo en vez de borrar sus archivos sueltos.", "It is part of {owner}: uninstall it instead of deleting its files one by one.");
            return;
        }
        let path = file.path.clone();
        let set = if duplicates { &mut self.marked_copies } else { &mut self.marked };
        if !set.remove(&path) {
            set.insert(path);
        }
        self.message.clear();
    }

    /// Marca todas las copias menos la más antigua de cada grupo.
    pub fn mark_copies(&mut self) {
        self.marked_copies = self.copies.iter().flatten().flat_map(|g| g.iter().skip(1)).map(|f| f.path.clone()).collect();
    }

    /// Lo marcado y su tamaño, listo para enviar a la Papelera. Err si no se debe.
    pub fn selection(&self, duplicates: bool) -> Result<(Vec<PathBuf>, u64), &'static str> {
        let chosen: Vec<&File> = if duplicates {
            for group in self.copies.iter().flatten() {
                let marked = group.iter().any(|f| self.marked_copies.contains(&f.path));
                // Tiene que quedar una copia sin marcar, y seguir existiendo.
                if marked && !group.iter().any(|f| !self.marked_copies.contains(&f.path) && f.path.is_file()) {
                    return Err(t("Has marcado todas las copias de un archivo. Deja al menos una sin marcar.", "You marked every copy of a file. Leave at least one unmarked."));
                }
            }
            self.copies.iter().flatten().flatten().filter(|f| self.marked_copies.contains(&f.path)).collect()
        } else {
            self.files.iter().flatten().filter(|f| self.marked.contains(&f.path)).collect()
        };
        let chosen: Vec<&File> = chosen.into_iter().filter(|f| f.owner.is_none()).collect();
        if chosen.is_empty() {
            return Err(t("No hay nada marcado.", "Nothing is marked."));
        }
        Ok((chosen.iter().map(|f| f.path.clone()).collect(), chosen.iter().map(|f| f.size).sum()))
    }

    /// Quita de las listas lo que ya no está en disco.
    pub fn forget(&mut self, gone: &HashSet<PathBuf>) {
        if let Some(files) = &mut self.files {
            files.retain(|f| !gone.contains(&f.path));
        }
        if let Some(copies) = &mut self.copies {
            copies.iter_mut().for_each(|g| g.retain(|f| !gone.contains(&f.path)));
            copies.retain(|g| g.len() > 1);
        }
        self.marked.retain(|p| !gone.contains(p));
        self.marked_copies.retain(|p| !gone.contains(p));
    }

    /// Botones de la barra, de izquierda a derecha, con su texto.
    pub fn buttons(&self, duplicates: bool) -> Vec<(Button, String)> {
        if self.working.is_some() {
            return vec![(Button::Scan, t("Detener (Esc)", "Stop (Esc)").into())];
        }
        let marked = if duplicates { self.marked_copies.len() } else { self.marked.len() };
        let mut list = if duplicates {
            vec![(Button::FindCopies, t("Buscar duplicados", "Find duplicates").to_string()), (Button::MarkCopies, t("Marcar copias", "Mark copies").to_string())]
        } else {
            let place = match self.place {
                0 => t("Tus carpetas", "Your folders").to_string(),
                n => tf!("Disco {}", "Drive {}", self.drives[n - 1].display().to_string().trim_end_matches('\\')),
            };
            let order = [t("Más grandes", "Largest"), t("Más antiguos", "Oldest"), t("Más nuevos", "Newest"), t("Por nombre", "By name")][self.order];
            vec![
                (Button::Scan, t("Analizar", "Scan").to_string()),
                (Button::Where, place),
                (Button::Minimum, tf!("Desde {}", "From {}", bytes_text(MINIMUMS[self.minimum] << 20))),
                (Button::Category, self.category.map_or(t("Todo tipo", "All types"), lang::name).to_string()),
                (Button::Order, order.to_string()),
            ]
        };
        if marked > 0 {
            list.push((Button::Recycle, tf!("A la Papelera ({marked})", "Recycle ({marked})")));
        } else if !duplicates && self.files.is_some() {
            // Con algo marcado no cabe, y conviene no perder de vista lo que se va a borrar.
            if self.show_folders {
                list.truncate(3);
            }
            list.push((Button::Folders, if self.show_folders { t("Ver archivos", "See files") } else { t("Carpetas", "Folders") }.to_string()));
        }
        list
    }

    pub fn click(&mut self, button: Button) {
        match button {
            Button::Where => self.place = (self.place + 1) % (self.drives.len() + 1),
            Button::Minimum => self.minimum = (self.minimum + 1) % MINIMUMS.len(),
            Button::Category => {
                // Todo tipo -> cada categoría presente -> todo tipo.
                let all = scan::CATEGORIES.iter().map(|c| c.0).chain([scan::OTHER]);
                let present: Vec<&str> = all.filter(|c| self.files.iter().flatten().any(|f| f.category == *c)).collect();
                let next = self.category.map_or(0, |c| present.iter().position(|p| *p == c).map_or(0, |i| i + 1));
                self.category = present.get(next).copied();
            }
            Button::Order => self.order = (self.order + 1) % 4,
            Button::MarkCopies => self.mark_copies(),
            Button::Folders => self.show_folders = !self.show_folders,
            _ => {}
        }
    }

    pub fn summary(&self, duplicates: bool) -> String {
        if self.working.is_some() {
            return self.progress.lock().map(|p| p.clone()).unwrap_or_default();
        }
        if !self.message.is_empty() {
            return self.message.clone();
        }
        let set = if duplicates { &self.marked_copies } else { &self.marked };
        if !set.is_empty() {
            let size: u64 = match duplicates {
                true => self.copies.iter().flatten().flatten().filter(|f| set.contains(&f.path)).map(|f| f.size).sum(),
                false => self.files.iter().flatten().filter(|f| set.contains(&f.path)).map(|f| f.size).sum(),
            };
            return tf!("{} marcados, {}. Supr: a la Papelera.", "{} marked, {}. Del: send to Recycle Bin.", set.len(), bytes_text(size));
        }
        if !duplicates && self.show_folders {
            return tf!("{} carpetas de más de 200 MB en el último análisis · Intro o Mostrar: abrir en el Explorador", "{} folders over 200 MB in the last scan · Enter or Show: open in Explorer", self.folders.len());
        }
        match (duplicates, &self.files, &self.copies) {
            (false, None, _) => t("Pulsa Analizar (F5) para buscar los archivos que más ocupan.", "Press Scan (F5) to find the largest files.").into(),
            (false, Some(f), _) => tf!(
                "{} archivos, {}. Espacio: marcar · Ctrl+O: mostrar en su carpeta · escribe para filtrar",
                "{} files, {}. Space: mark · Ctrl+O: show in folder · type to filter",
                f.len(),
                bytes_text(f.iter().map(|x| x.size).sum())
            ),
            (true, _, None) => t("Compara el contenido de los archivos pesados. Si no has analizado, se analiza primero.", "Compares the content of large files. If you have not scanned, it scans first.").into(),
            (true, _, Some(c)) if c.is_empty() => t("No hay copias idénticas en el último análisis.", "No identical copies in the last scan.").into(),
            (true, _, Some(c)) => tf!("{} archivos con copias, {} recuperables.", "{} files with copies, {} recoverable.", c.len(), bytes_text(c.iter().map(|g| scan::wasted(g)).sum())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, owner: Option<&str>) -> File {
        File { path: path.into(), size: 10, date: String::new(), category: scan::OTHER, owner: owner.map(String::from) }
    }

    #[test]
    fn no_marca_lo_de_un_juego_ni_borra_todas_las_copias() {
        let real = std::env::current_exe().unwrap();
        let mut s = State::new();
        s.files = Some(vec![file(r"X:\a", Some("Juego")), file(r"X:\b", None)]);
        s.rebuild(false, "");
        s.toggle(0, false);
        assert!(s.marked.is_empty() && !s.message.is_empty());
        s.toggle(1, false);
        assert_eq!(s.selection(false).unwrap().1, 10);

        s.copies = Some(vec![vec![file(real.to_str().unwrap(), None), file(r"X:\copia", None)]]);
        s.mark_copies();
        assert_eq!(s.selection(true).unwrap().0, [PathBuf::from(r"X:\copia")]);
        s.marked_copies.insert(real.clone());
        assert!(s.selection(true).is_err());
        // La copia que queda sin marcar tiene que existir.
        s.marked_copies = [real].into();
        assert!(s.selection(true).is_err());
    }
}
