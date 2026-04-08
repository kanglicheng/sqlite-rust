use crate::error::{Result, SqliteError};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};

pub const PAGE_SIZE: usize = 4096;
pub const MAX_PAGES: usize = 1024;

/// A single page of raw bytes.
pub type Page = [u8; PAGE_SIZE];

/// The Pager manages reading and writing fixed-size pages to/from disk,
/// with an in-memory page cache.
pub struct Pager {
    file: File,
    pub num_pages: u32,
    /// In-memory cache: Option means the slot may be empty (not yet loaded).
    pages: Vec<Option<Box<Page>>>,
}

impl Pager {
    pub fn open(path: &str) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;

        let file_len = file.metadata()?.len() as usize;
        if file_len % PAGE_SIZE != 0 {
            return Err(SqliteError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Database file is not a whole number of pages",
            )));
        }

        let num_pages = (file_len / PAGE_SIZE) as u32;
        let mut pages = Vec::with_capacity(MAX_PAGES);
        for _ in 0..MAX_PAGES {
            pages.push(None);
        }

        Ok(Pager {
            file,
            num_pages,
            pages,
        })
    }

    /// Get a mutable reference to a page, loading it from disk if necessary.
    /// If the page_num is beyond the current file, allocate a new blank page.
    pub fn get_page(&mut self, page_num: u32) -> Result<&mut Page> {
        if page_num as usize >= MAX_PAGES {
            return Err(SqliteError::BTreeFull);
        }

        if self.pages[page_num as usize].is_none() {
            let mut page = Box::new([0u8; PAGE_SIZE]);

            // If the page exists on disk, read it in
            if page_num < self.num_pages {
                self.file
                    .seek(SeekFrom::Start(page_num as u64 * PAGE_SIZE as u64))?;
                self.file.read_exact(page.as_mut())?;
            }

            self.pages[page_num as usize] = Some(page);

            if page_num >= self.num_pages {
                self.num_pages = page_num + 1;
            }
        }

        Ok(self.pages[page_num as usize].as_mut().unwrap().as_mut())
    }

    /// Flush all dirty pages to disk.
    pub fn flush(&mut self) -> Result<()> {
        for i in 0..self.num_pages as usize {
            if let Some(ref page) = self.pages[i] {
                self.file
                    .seek(SeekFrom::Start(i as u64 * PAGE_SIZE as u64))?;
                self.file.write_all(page.as_ref())?;
            }
        }
        self.file.sync_all()?;
        Ok(())
    }
}
