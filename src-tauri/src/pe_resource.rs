//! Reads one resource out of a Windows executable (a PE image) without
//! loading it, so the package embedded in BOINC's setup program can be
//! unpacked — and the parsing tested — on any platform.
//!
//! Layout reference: "PE Format" in the Microsoft documentation, sections
//! "Optional Header Data Directories" and "The .rsrc Section".

const PE_HEADER_POINTER_OFFSET: usize = 0x3c;
const PE_SIGNATURE: &[u8] = b"PE\0\0";
const COFF_HEADER_SIZE: usize = 20;
const COFF_SECTION_COUNT_OFFSET: usize = 2;
const COFF_OPTIONAL_HEADER_SIZE_OFFSET: usize = 16;
const PE32_MAGIC: u16 = 0x10b;
const PE32_PLUS_MAGIC: u16 = 0x20b;
const PE32_DATA_DIRECTORIES_OFFSET: usize = 96;
const PE32_PLUS_DATA_DIRECTORIES_OFFSET: usize = 112;
const DATA_DIRECTORY_SIZE: usize = 8;
const RESOURCE_TABLE_INDEX: usize = 2;
const SECTION_HEADER_SIZE: usize = 40;
const SECTION_VIRTUAL_SIZE_OFFSET: usize = 8;
const SECTION_VIRTUAL_ADDRESS_OFFSET: usize = 12;
const SECTION_RAW_DATA_SIZE_OFFSET: usize = 16;
const SECTION_RAW_DATA_OFFSET_OFFSET: usize = 20;
const RESOURCE_DIRECTORY_HEADER_SIZE: usize = 16;
const RESOURCE_DIRECTORY_NAMED_COUNT_OFFSET: usize = 12;
const RESOURCE_DIRECTORY_ID_COUNT_OFFSET: usize = 14;
const RESOURCE_DIRECTORY_ENTRY_SIZE: usize = 8;
const RESOURCE_ENTRY_TARGET_OFFSET: usize = 4;
const RESOURCE_DATA_SIZE_OFFSET: usize = 4;
/// In a resource directory entry: the name is a string, or the entry
/// leads to another directory rather than to the data.
const RESOURCE_ENTRY_FLAG: u32 = 0x8000_0000;

/// The resource `type_name` / `id` (any language) of `image`, or `None`
/// if the image is malformed or has no such resource.
pub(crate) fn find_resource<'a>(image: &'a [u8], type_name: &str, id: u16) -> Option<&'a [u8]> {
    let pe = PeImage::parse(image)?;
    let type_directory = pe.subdirectory(pe.resource_root, &EntryName::Named(type_name))?;
    let name_directory = pe.subdirectory(type_directory, &EntryName::Id(id))?;
    pe.first_data(name_directory)
}

enum EntryName<'a> {
    Named(&'a str),
    Id(u16),
}

struct Section {
    virtual_address: u32,
    virtual_size: u32,
    raw_data_offset: u32,
    raw_data_size: u32,
}

struct PeImage<'a> {
    image: &'a [u8],
    sections: Vec<Section>,
    /// File offset of the root resource directory; every offset inside the
    /// resource tree is relative to it.
    resource_root: usize,
}

impl<'a> PeImage<'a> {
    fn parse(image: &'a [u8]) -> Option<Self> {
        let pe_header = usize::try_from(read_u32(image, PE_HEADER_POINTER_OFFSET)?).ok()?;
        if image.get(pe_header..pe_header.checked_add(PE_SIGNATURE.len())?)? != PE_SIGNATURE {
            return None;
        }
        let coff_header = pe_header + PE_SIGNATURE.len();
        let section_count = read_u16(image, coff_header + COFF_SECTION_COUNT_OFFSET)?;
        let optional_header_size = usize::from(read_u16(
            image,
            coff_header + COFF_OPTIONAL_HEADER_SIZE_OFFSET,
        )?);
        let optional_header = coff_header + COFF_HEADER_SIZE;

        let data_directories = optional_header
            + match read_u16(image, optional_header)? {
                PE32_MAGIC => PE32_DATA_DIRECTORIES_OFFSET,
                PE32_PLUS_MAGIC => PE32_PLUS_DATA_DIRECTORIES_OFFSET,
                _ => return None,
            };
        let resource_table = data_directories + RESOURCE_TABLE_INDEX * DATA_DIRECTORY_SIZE;
        if resource_table + DATA_DIRECTORY_SIZE > optional_header + optional_header_size {
            return None;
        }
        let resource_table_address = read_u32(image, resource_table)?;

        let section_table = optional_header + optional_header_size;
        let sections = (0..usize::from(section_count))
            .map(|index| read_section(image, section_table + index * SECTION_HEADER_SIZE))
            .collect::<Option<Vec<_>>>()?;

        let resource_root = file_offset(&sections, resource_table_address)?;
        Some(PeImage {
            image,
            sections,
            resource_root,
        })
    }

    /// Target of the first entry named `wanted` in the directory at `directory`.
    fn find_entry(&self, directory: usize, wanted: Option<&EntryName>) -> Option<u32> {
        let named_count = read_u16(
            self.image,
            directory + RESOURCE_DIRECTORY_NAMED_COUNT_OFFSET,
        )?;
        let id_count = read_u16(self.image, directory + RESOURCE_DIRECTORY_ID_COUNT_OFFSET)?;
        let entries = directory + RESOURCE_DIRECTORY_HEADER_SIZE;
        (0..usize::from(named_count) + usize::from(id_count)).find_map(|index| {
            let entry = entries + index * RESOURCE_DIRECTORY_ENTRY_SIZE;
            let name = read_u32(self.image, entry)?;
            let is_wanted = match wanted {
                None => true,
                Some(wanted) => self.entry_name_matches(name, wanted),
            };
            is_wanted
                .then(|| read_u32(self.image, entry + RESOURCE_ENTRY_TARGET_OFFSET))
                .flatten()
        })
    }

    fn entry_name_matches(&self, name: u32, wanted: &EntryName) -> bool {
        match wanted {
            EntryName::Id(id) => name & RESOURCE_ENTRY_FLAG == 0 && name == u32::from(*id),
            EntryName::Named(wanted_name) => {
                name & RESOURCE_ENTRY_FLAG != 0
                    && self
                        .read_name(name & !RESOURCE_ENTRY_FLAG)
                        .is_some_and(|entry_name| entry_name == *wanted_name)
            }
        }
    }

    /// Resource names are a 16-bit length followed by UTF-16 code units.
    fn read_name(&self, offset: u32) -> Option<String> {
        let start = self
            .resource_root
            .checked_add(usize::try_from(offset).ok()?)?;
        let length = usize::from(read_u16(self.image, start)?);
        let units = (0..length)
            .map(|index| read_u16(self.image, start + 2 + index * 2))
            .collect::<Option<Vec<_>>>()?;
        String::from_utf16(&units).ok()
    }

    fn subdirectory(&self, directory: usize, name: &EntryName) -> Option<usize> {
        let target = self.find_entry(directory, Some(name))?;
        if target & RESOURCE_ENTRY_FLAG == 0 {
            return None;
        }
        self.resource_root
            .checked_add(usize::try_from(target & !RESOURCE_ENTRY_FLAG).ok()?)
    }

    fn first_data(&self, directory: usize) -> Option<&'a [u8]> {
        let target = self.find_entry(directory, None)?;
        if target & RESOURCE_ENTRY_FLAG != 0 {
            return None;
        }
        let data_entry = self
            .resource_root
            .checked_add(usize::try_from(target).ok()?)?;
        let data_address = read_u32(self.image, data_entry)?;
        let data_size = usize::try_from(read_u32(
            self.image,
            data_entry + RESOURCE_DATA_SIZE_OFFSET,
        )?)
        .ok()?;
        let start = file_offset(&self.sections, data_address)?;
        self.image.get(start..start.checked_add(data_size)?)
    }
}

fn read_section(image: &[u8], header: usize) -> Option<Section> {
    Some(Section {
        virtual_size: read_u32(image, header + SECTION_VIRTUAL_SIZE_OFFSET)?,
        virtual_address: read_u32(image, header + SECTION_VIRTUAL_ADDRESS_OFFSET)?,
        raw_data_size: read_u32(image, header + SECTION_RAW_DATA_SIZE_OFFSET)?,
        raw_data_offset: read_u32(image, header + SECTION_RAW_DATA_OFFSET_OFFSET)?,
    })
}

/// Translates a relative virtual address into a file offset.
fn file_offset(sections: &[Section], address: u32) -> Option<usize> {
    sections.iter().find_map(|section| {
        let delta = address.checked_sub(section.virtual_address)?;
        // A zero virtual size means the section is as large as its file data.
        let mapped_size = match section.virtual_size {
            0 => section.raw_data_size,
            size => size,
        };
        // Past the file data the section is zero-filled in memory only.
        if delta >= mapped_size || delta >= section.raw_data_size {
            return None;
        }
        usize::try_from(section.raw_data_offset.checked_add(delta)?).ok()
    })
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let field = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes(field.try_into().ok()?))
}

fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let field = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes(field.try_into().ok()?))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const SECTION_FILE_OFFSET: u32 = 0x200;
    const SECTION_ADDRESS: u32 = 0x1000;
    const ENGLISH_LANGUAGE_ID: u32 = 1033;

    /// A minimal PE image with one resource, `type_name` / `id` / English.
    pub(crate) fn build_image(magic: u16, type_name: &str, id: u16, payload: &[u8]) -> Vec<u8> {
        let rsrc = build_resource_section(type_name, id, payload);
        let data_directories_offset = if magic == PE32_MAGIC {
            PE32_DATA_DIRECTORIES_OFFSET
        } else {
            PE32_PLUS_DATA_DIRECTORIES_OFFSET
        };
        let optional_header_size = data_directories_offset + 16 * DATA_DIRECTORY_SIZE;

        let pe_header = 0x40;
        let mut image = vec![0u8; pe_header];
        image[..2].copy_from_slice(b"MZ");
        put_u32(&mut image, PE_HEADER_POINTER_OFFSET, pe_header as u32);

        image.extend_from_slice(PE_SIGNATURE);
        let coff_header = image.len();
        image.resize(coff_header + COFF_HEADER_SIZE, 0);
        put_u16(&mut image, coff_header + COFF_SECTION_COUNT_OFFSET, 1);
        put_u16(
            &mut image,
            coff_header + COFF_OPTIONAL_HEADER_SIZE_OFFSET,
            optional_header_size as u16,
        );

        let optional_header = image.len();
        image.resize(optional_header + optional_header_size, 0);
        put_u16(&mut image, optional_header, magic);
        let resource_table =
            optional_header + data_directories_offset + RESOURCE_TABLE_INDEX * DATA_DIRECTORY_SIZE;
        put_u32(&mut image, resource_table, SECTION_ADDRESS);
        put_u32(&mut image, resource_table + 4, rsrc.len() as u32); // table size

        let section_header = image.len();
        image.resize(section_header + SECTION_HEADER_SIZE, 0);
        image[section_header..section_header + 5].copy_from_slice(b".rsrc");
        put_u32(
            &mut image,
            section_header + SECTION_VIRTUAL_SIZE_OFFSET,
            rsrc.len() as u32,
        );
        put_u32(
            &mut image,
            section_header + SECTION_VIRTUAL_ADDRESS_OFFSET,
            SECTION_ADDRESS,
        );
        put_u32(
            &mut image,
            section_header + SECTION_RAW_DATA_SIZE_OFFSET,
            rsrc.len() as u32,
        );
        put_u32(
            &mut image,
            section_header + SECTION_RAW_DATA_OFFSET_OFFSET,
            SECTION_FILE_OFFSET,
        );

        image.resize(SECTION_FILE_OFFSET as usize, 0);
        image.extend_from_slice(&rsrc);
        image
    }

    /// root -> named type -> numeric id -> language -> data entry -> payload
    fn build_resource_section(type_name: &str, id: u16, payload: &[u8]) -> Vec<u8> {
        let directory_size = RESOURCE_DIRECTORY_HEADER_SIZE + RESOURCE_DIRECTORY_ENTRY_SIZE;
        let type_directory = directory_size;
        let id_directory = 2 * directory_size;
        let data_entry = 3 * directory_size;
        let data_entry_size = 16;
        let name = data_entry + data_entry_size;
        let name_units: Vec<u16> = type_name.encode_utf16().collect();
        let payload_offset = name + 2 + 2 * name_units.len();

        let mut rsrc = vec![0u8; payload_offset];
        let mut put_directory = |at: usize, is_named: bool, entry_name: u32, target: u32| {
            let count_offset = if is_named {
                RESOURCE_DIRECTORY_NAMED_COUNT_OFFSET
            } else {
                RESOURCE_DIRECTORY_ID_COUNT_OFFSET
            };
            put_u16(&mut rsrc, at + count_offset, 1);
            let entry = at + RESOURCE_DIRECTORY_HEADER_SIZE;
            put_u32(&mut rsrc, entry, entry_name);
            put_u32(&mut rsrc, entry + RESOURCE_ENTRY_TARGET_OFFSET, target);
        };
        put_directory(
            0,
            true,
            RESOURCE_ENTRY_FLAG | name as u32,
            RESOURCE_ENTRY_FLAG | type_directory as u32,
        );
        put_directory(
            type_directory,
            false,
            u32::from(id),
            RESOURCE_ENTRY_FLAG | id_directory as u32,
        );
        put_directory(id_directory, false, ENGLISH_LANGUAGE_ID, data_entry as u32);
        put_u32(
            &mut rsrc,
            data_entry,
            SECTION_ADDRESS + payload_offset as u32,
        );
        put_u32(
            &mut rsrc,
            data_entry + RESOURCE_DATA_SIZE_OFFSET,
            payload.len() as u32,
        );
        put_u16(&mut rsrc, name, name_units.len() as u16);
        for (index, unit) in name_units.iter().enumerate() {
            put_u16(&mut rsrc, name + 2 + index * 2, *unit);
        }
        rsrc.extend_from_slice(payload);
        rsrc
    }

    fn put_u16(bytes: &mut [u8], offset: usize, value: u16) {
        bytes[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn finds_a_resource_in_a_pe32_plus_image() {
        let image = build_image(PE32_PLUS_MAGIC, "BINARY", 103, b"package");
        assert_eq!(find_resource(&image, "BINARY", 103), Some(&b"package"[..]));
    }

    #[test]
    fn finds_a_resource_in_a_pe32_image() {
        let image = build_image(PE32_MAGIC, "BINARY", 103, b"package");
        assert_eq!(find_resource(&image, "BINARY", 103), Some(&b"package"[..]));
    }

    #[test]
    fn misses_a_resource_with_another_type_or_id() {
        let image = build_image(PE32_PLUS_MAGIC, "BINARY", 103, b"package");
        assert_eq!(find_resource(&image, "BITMAP", 103), None);
        assert_eq!(find_resource(&image, "BINARY", 102), None);
    }

    #[test]
    fn rejects_an_image_that_is_not_a_pe_file() {
        assert_eq!(find_resource(b"MZ but nothing else", "BINARY", 103), None);
        assert_eq!(find_resource(&[0u8; 0x200], "BINARY", 103), None);
    }

    #[test]
    fn rejects_every_truncated_image_without_panicking() {
        let image = build_image(PE32_PLUS_MAGIC, "BINARY", 103, b"package");
        for length in 0..image.len() {
            assert_eq!(
                find_resource(&image[..length], "BINARY", 103),
                None,
                "length {length}"
            );
        }
    }
}
