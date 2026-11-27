use crate::console_input::append_win32_attr_ansi;
use crate::protocol::WorkerEvent;
use std::ptr::copy_nonoverlapping;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Console::{
    GetConsoleScreenBufferInfo, GetConsoleTitleW, ReadConsoleOutputW, CHAR_INFO,
    CONSOLE_SCREEN_BUFFER_INFO, COORD, SMALL_RECT,
};

pub enum PollOut {
    Failed,
    Unchanged,
    Screen(WorkerEvent),
}

pub struct PollerBuffers {
    vis_cells: Vec<CHAR_INFO>,
    all_cells: Vec<CHAR_INFO>,
    title_buf: Vec<u16>,
    out: String,
    last_quick_hash: u64,
    last_full_hash: u64,
    max_seen_end_y: i16,
    last_buf_h: i16,
}

impl PollerBuffers {
    pub fn new() -> Self {
        Self {
            vis_cells: Vec::new(),
            all_cells: Vec::new(),
            title_buf: vec![0u16; 512],
            out: String::with_capacity(8192),
            last_quick_hash: 0,
            last_full_hash: 0,
            max_seen_end_y: 0,
            last_buf_h: 0,
        }
    }
}

pub unsafe fn read_console_title() -> String {
    let mut buf = vec![0u16; 512];
    let n = GetConsoleTitleW(buf.as_mut_ptr(), buf.len() as u32) as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
        .trim()
        .to_string()
}

pub unsafe fn read_console_dims(h_conout: HANDLE) -> (u16, u16) {
    let mut csbi: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
    if GetConsoleScreenBufferInfo(h_conout, &mut csbi) != 0 {
        let cols = (csbi.srWindow.Right - csbi.srWindow.Left + 1).max(20) as u16;
        let rows = (csbi.srWindow.Bottom - csbi.srWindow.Top + 1).max(5) as u16;
        (cols, rows)
    } else {
        (120, 30)
    }
}

#[inline]
fn fnv_u16(h: &mut u64, v: u16) {
    *h ^= (v & 0xFF) as u64;
    *h = h.wrapping_mul(0x100000001b3);
    *h ^= (v >> 8) as u64;
    *h = h.wrapping_mul(0x100000001b3);
}

unsafe fn read_console_band(
    h_conout: HANDLE,
    buf_w: usize,
    y_start: i16,
    y_end: i16,
    dst: &mut [CHAR_INFO],
) -> bool {
    if y_end < y_start {
        return true;
    }
    let total_rows = (y_end - y_start + 1) as usize;
    let chunk_rows = (12_000 / buf_w.max(1)).max(1);
    let mut offset_row = 0usize;
    while offset_row < total_rows {
        let take = chunk_rows.min(total_rows - offset_row);
        let y0 = y_start + offset_row as i16;
        let mut rect = SMALL_RECT {
            Left: 0,
            Top: y0,
            Right: (buf_w - 1) as i16,
            Bottom: y0 + (take as i16) - 1,
        };
        let slice = &mut dst[offset_row * buf_w..(offset_row + take) * buf_w];
        let ok = ReadConsoleOutputW(
            h_conout,
            slice.as_mut_ptr(),
            COORD {
                X: buf_w as i16,
                Y: take as i16,
            },
            COORD { X: 0, Y: 0 },
            &mut rect,
        );
        if ok == 0 {
            return false;
        }
        offset_row += take;
    }
    true
}

pub unsafe fn poll_screen_snapshot(
    h_conout: HANDLE,
    bufs: &mut PollerBuffers,
    first: bool,
    force_full: bool,
) -> PollOut {
    let mut csbi: CONSOLE_SCREEN_BUFFER_INFO = std::mem::zeroed();
    if GetConsoleScreenBufferInfo(h_conout, &mut csbi) == 0 {
        return PollOut::Failed;
    }

    let buf_w = csbi.dwSize.X.clamp(1, 512) as usize;
    let max_y = csbi.dwSize.Y.saturating_sub(1).max(0);
    let win_top = csbi.srWindow.Top.clamp(0, max_y);
    let win_bot = csbi.srWindow.Bottom.clamp(win_top, max_y);
    let cur_y = csbi.dwCursorPosition.Y.clamp(0, max_y);
    let base_end_y = cur_y.max(win_bot).min(max_y);
    let prev_max_seen = if first || force_full || csbi.dwSize.Y < bufs.last_buf_h {
        0
    } else {
        bufs.max_seen_end_y
    };
    let end_y = base_end_y.max(prev_max_seen).min(max_y);

    let vis_top = if win_top > cur_y && (win_top - cur_y) <= 32 {
        cur_y
    } else {
        win_top
    };
    let vis_bot = if end_y > win_bot && (end_y - vis_top) <= 200 {
        end_y
    } else {
        win_bot.max(vis_top)
    };
    let vis_rows = (vis_bot - vis_top + 1).max(1) as usize;
    let vis_count = buf_w * vis_rows;
    if bufs.vis_cells.len() < vis_count {
        bufs.vis_cells.resize_with(vis_count, || std::mem::zeroed());
    }
    if !read_console_band(
        h_conout,
        buf_w,
        vis_top,
        vis_bot,
        &mut bufs.vis_cells[..vis_count],
    ) {
        return PollOut::Failed;
    }

    let tlen = (GetConsoleTitleW(bufs.title_buf.as_mut_ptr(), bufs.title_buf.len() as u32) as usize)
        .min(bufs.title_buf.len());

    let mut qh: u64 = 0xcbf29ce484222325;
    for v in [
        csbi.dwSize.X as u16,
        csbi.dwSize.Y as u16,
        csbi.dwCursorPosition.X as u16,
        csbi.dwCursorPosition.Y as u16,
        csbi.srWindow.Left as u16,
        csbi.srWindow.Top as u16,
        csbi.srWindow.Right as u16,
        csbi.srWindow.Bottom as u16,
        csbi.wAttributes,
    ] {
        fnv_u16(&mut qh, v);
    }
    for &u in &bufs.title_buf[..tlen] {
        fnv_u16(&mut qh, u);
    }
    for cell in &bufs.vis_cells[..vis_count] {
        fnv_u16(&mut qh, cell.Char.UnicodeChar);
        fnv_u16(&mut qh, cell.Attributes);
    }

    if !first && !force_full && qh == bufs.last_quick_hash {
        return PollOut::Unchanged;
    }

    let total_rows = (end_y + 1).max(1) as usize;
    let total_cells = buf_w * total_rows;
    if bufs.all_cells.len() < total_cells {
        bufs.all_cells
            .resize_with(total_cells, || std::mem::zeroed());
    }
    if vis_top > 0 {
        if !read_console_band(
            h_conout,
            buf_w,
            0,
            vis_top - 1,
            &mut bufs.all_cells[..vis_top as usize * buf_w],
        ) {
            return PollOut::Failed;
        }
    }
    let vis_dst_off = vis_top as usize * buf_w;
    copy_nonoverlapping(
        bufs.vis_cells.as_ptr(),
        bufs.all_cells[vis_dst_off..vis_dst_off + vis_count].as_mut_ptr(),
        vis_count,
    );
    if vis_bot < end_y {
        let tail_off = (vis_bot + 1) as usize * buf_w;
        if !read_console_band(
            h_conout,
            buf_w,
            vis_bot + 1,
            end_y,
            &mut bufs.all_cells[tail_off..total_cells],
        ) {
            return PollOut::Failed;
        }
    }
    bufs.last_quick_hash = qh;
    bufs.last_buf_h = csbi.dwSize.Y;

    let cells = &bufs.all_cells[..total_cells];
    let default_bg = csbi.wAttributes & 0xF0;
    let (first_non_empty, last_row) =
        compute_content_row_bounds(cells, buf_w, total_rows, csbi.dwCursorPosition.Y, default_bg);
    bufs.max_seen_end_y = (last_row as i16).min(max_y);
    let cursor_rel_y = csbi.dwCursorPosition.Y.clamp(0, (total_rows - 1) as i16) as usize;

    bufs.out.clear();
    for r in first_non_empty..=last_row {
        let row = &cells[r * buf_w..(r + 1) * buf_w];
        let mut last_col = 0usize;
        for (i, cell) in row.iter().enumerate() {
            if cell.Char.UnicodeChar > 32 || (cell.Attributes & 0xF0) != 0 {
                last_col = i + 1;
            }
        }
        let mut cur_attr: u16 = 0x07;
        for cell in &row[..last_col] {
            let attr = cell.Attributes & 0xFF;
            if attr != cur_attr {
                append_win32_attr_ansi(&mut bufs.out, attr);
                cur_attr = attr;
            }
            let ch = cell.Char.UnicodeChar;
            if ch == 0 {
                bufs.out.push(' ');
            } else if let Some(c) = char::from_u32(ch as u32) {
                bufs.out.push(c);
            }
        }
        if cur_attr != 0x07 {
            bufs.out.push_str("\x1b[0m");
        }
        if r < last_row {
            bufs.out.push('\n');
        }
    }

    let cols = (csbi.srWindow.Right - csbi.srWindow.Left + 1).max(20) as u16;
    let rows = (csbi.srWindow.Bottom - csbi.srWindow.Top + 1).max(5) as u16;
    let cursor_x = csbi.dwCursorPosition.X.max(0) as u16;
    let cursor_y = cursor_rel_y.saturating_sub(first_non_empty) as u16;

    let mut h: u64 = 0xcbf29ce484222325;
    for b in bufs.out.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    for &u in &bufs.title_buf[..tlen] {
        fnv_u16(&mut h, u);
    }
    fnv_u16(&mut h, cursor_x);
    fnv_u16(&mut h, cursor_y);
    fnv_u16(&mut h, cols);
    fnv_u16(&mut h, rows);

    if !first && !force_full && h == bufs.last_full_hash {
        return PollOut::Unchanged;
    }
    bufs.last_full_hash = h;

    let title = String::from_utf16_lossy(&bufs.title_buf[..tlen])
        .trim()
        .to_string();
    PollOut::Screen(WorkerEvent::Screen {
        text: bufs.out.clone(),
        title,
        cols,
        rows,
        cursor_x,
        cursor_y,
    })
}

unsafe fn compute_content_row_bounds(
    cells: &[CHAR_INFO],
    buf_w: usize,
    total_rows: usize,
    cursor_y: i16,
    default_bg: u16,
) -> (usize, usize) {
    let is_row_non_empty = |row: &[CHAR_INFO]| {
        row.iter().any(|c| {
            c.Char.UnicodeChar > 32
                || ((c.Attributes & 0xF0) != 0 && (c.Attributes & 0xF0) != default_bg)
        })
    };
    let cursor_rel_y = cursor_y.clamp(0, (total_rows - 1) as i16) as usize;
    let mut first_non_empty = cursor_rel_y;
    for r in 0..total_rows {
        if is_row_non_empty(&cells[r * buf_w..(r + 1) * buf_w]) {
            first_non_empty = r.min(cursor_rel_y);
            break;
        }
    }
    let mut last_row = cursor_rel_y;
    for r in (first_non_empty..total_rows).rev() {
        if is_row_non_empty(&cells[r * buf_w..(r + 1) * buf_w]) {
            last_row = r.max(cursor_rel_y);
            break;
        }
    }
    (first_non_empty, last_row)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cls_shrinks_max_seen_end_y_to_active_content_height() {
        let buf_w = 10usize;
        let total_rows = 80usize;
        let max_y = 200i16;
        unsafe {
            let mut cells: Vec<CHAR_INFO> = vec![std::mem::zeroed(); buf_w * total_rows];
            for c in &mut cells {
                c.Char.UnicodeChar = ' ' as u16;
                c.Attributes = 0x07;
            }
            cells[75 * buf_w].Char.UnicodeChar = 'X' as u16;
            let (_, last1) = compute_content_row_bounds(&cells, buf_w, total_rows, 75, 0);
            let mut max_seen = (last1 as i16).min(max_y);
            assert_eq!(max_seen, 75);

            cells[75 * buf_w].Char.UnicodeChar = ' ' as u16;
            cells[0].Char.UnicodeChar = '>' as u16;
            let (first2, last2) = compute_content_row_bounds(&cells, buf_w, total_rows, 0, 0);
            max_seen = (last2 as i16).min(max_y);
            assert_eq!((first2, last2, max_seen), (0, 0, 0));
        }
    }
}
