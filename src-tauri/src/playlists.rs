//! Reading and writing M3U/M3U8 playlist files chosen in the native open and
//! save dialogs. The front end parses and builds the M3U text (`src/playlists.ts`);
//! these commands only touch the disk, so the webview needs no file-system
//! permission of its own.

use std::path::Path;

/// A playlist chosen by hand is a text file; anything this big isn't one.
const MAX_BYTES: u64 = 4 * 1024 * 1024;

/// M3U files from older players are often Windows-1252 rather than UTF-8.
/// Decode UTF-8 (with or without BOM) and fall back to Windows-1252 for the
/// few bytes that differ from Latin-1.
pub fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    bytes
        .iter()
        .map(|&byte| match byte {
            0x80 => '€',
            0x82 => '‚',
            0x83 => 'ƒ',
            0x84 => '„',
            0x85 => '…',
            0x86 => '†',
            0x87 => '‡',
            0x88 => 'ˆ',
            0x89 => '‰',
            0x8A => 'Š',
            0x8B => '‹',
            0x8C => 'Œ',
            0x8E => 'Ž',
            0x91 => '‘',
            0x92 => '’',
            0x93 => '“',
            0x94 => '”',
            0x95 => '•',
            0x96 => '–',
            0x97 => '—',
            0x98 => '˜',
            0x99 => '™',
            0x9A => 'š',
            0x9B => '›',
            0x9C => 'œ',
            0x9E => 'ž',
            0x9F => 'Ÿ',
            0x81 | 0x8D | 0x8F | 0x90 | 0x9D => ' ',
            other => other as char,
        })
        .collect()
}

pub fn read_playlist_text(path: &str) -> Result<String, String> {
    let path = Path::new(path);
    let meta = std::fs::metadata(path).map_err(|e| format!("No se pudo abrir la lista: {e}"))?;
    if meta.len() > MAX_BYTES {
        return Err("La lista es demasiado grande para ser M3U (más de 4 MB).".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("No se pudo leer la lista: {e}"))?;
    Ok(decode_text(&bytes))
}

pub fn write_playlist_text(path: &str, contents: &str) -> Result<String, String> {
    let path = Path::new(path);
    std::fs::write(path, contents.as_bytes())
        .map_err(|e| format!("No se pudo guardar la lista: {e}"))?;
    Ok(path.to_string_lossy().to_string())
}

#[tauri::command]
pub async fn playlist_read_file(path: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || read_playlist_text(&path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn playlist_write_file(path: String, contents: String) -> Result<String, String> {
    tokio::task::spawn_blocking(move || write_playlist_text(&path, &contents))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_utf8_with_and_without_bom_and_windows_1252() {
        assert_eq!(decode_text("hola\r\nmundo".as_bytes()), "hola\r\nmundo");
        assert_eq!(decode_text(b"\xEF\xBB\xBF#EXTM3U\n"), "#EXTM3U\n");
        // «Canción» in Windows-1252 (ó = 0xF3): invalid UTF-8, decodes as Latin-1.
        assert_eq!(decode_text(b"Canci\xF3n.mp3"), "Canción.mp3");
        // Smart quotes and dash from Windows-1252.
        assert_eq!(decode_text(b"\x93Song\x94 \x97 Artist"), "“Song” — Artist");
    }

    #[test]
    fn writes_and_reads_a_playlist_file() {
        let dir =
            std::env::temp_dir().join(format!("cumulo-playlist-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("lista.m3u8");
        let path_str = path.to_string_lossy().to_string();
        let text = "#EXTM3U\n#EXTINF:180,Artista - Título\n/Música/a.mp3\n";
        assert_eq!(write_playlist_text(&path_str, text).unwrap(), path_str);
        assert_eq!(read_playlist_text(&path_str).unwrap(), text);
        // Too big for a playlist.
        std::fs::write(&path, vec![b'a'; (MAX_BYTES as usize) + 1]).unwrap();
        assert!(read_playlist_text(&path_str).is_err());
        // Missing file is an error, not an empty playlist.
        assert!(read_playlist_text(&dir.join("no-existe.m3u").to_string_lossy()).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
