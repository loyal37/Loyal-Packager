//! Bounded little-endian reads shared by the legacy linker, UPS and usmap.
use super::Result;

pub(super) struct Reader<'a> {
    pub data: &'a [u8],
    pub pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    pub fn at(data: &'a [u8], pos: usize) -> Result<Self> {
        let mut r = Self::new(data);
        r.skip(pos)?;
        Ok(r)
    }

    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    pub fn take(&mut self, len: usize) -> Result<&'a [u8]> {
        if len > self.remaining() {
            return Err(format!(
                "0x{:x} 读取越界，需要 {len} B，剩余 {} B",
                self.pos,
                self.remaining()
            ));
        }
        let start = self.pos;
        self.pos += len;
        Ok(&self.data[start..self.pos])
    }

    pub fn skip(&mut self, len: usize) -> Result<()> {
        self.take(len).map(|_| ())
    }

    pub fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    pub fn i32(&mut self) -> Result<i32> {
        Ok(self.u32()? as i32)
    }

    pub fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    pub fn flag(&mut self) -> Result<bool> {
        match self.u32()? {
            0 => Ok(false),
            1 => Ok(true),
            v => Err(format!("0x{:x} 无效的归档布尔值 {v}", self.pos - 4)),
        }
    }

    pub fn count(&mut self) -> Result<usize> {
        let n = self.i32()?;
        usize::try_from(n).map_err(|_| format!("0x{:x} 无效的计数 {n}", self.pos - 4))
    }

    pub fn checked_count(&mut self, min_size: usize) -> Result<usize> {
        let n = self.count()?;
        if n > self.remaining() / min_size {
            return Err(format!("0x{:x} 数组越界 ({n} × {min_size})", self.pos - 4));
        }
        Ok(n)
    }

    pub fn array(&mut self, size: usize) -> Result<()> {
        let n = self.checked_count(size)?;
        self.skip(n * size)
    }

    fn string_bytes(&mut self) -> Result<(&'a [u8], bool)> {
        let n = self.i32()?;
        let wide = n < 0;
        let width = if wide { 2 } else { 1 };
        let len = (n.unsigned_abs() as usize)
            .checked_mul(width)
            .ok_or("字符串过长")?;
        let bytes = self.take(len)?;
        if len == 0 {
            return Ok((bytes, wide));
        }
        if bytes[len - width..].iter().any(|b| *b != 0) {
            return Err("FString 缺少终止符".into());
        }
        Ok((&bytes[..len - width], wide))
    }

    pub fn skip_string(&mut self) -> Result<()> {
        self.string_bytes().map(|_| ())
    }

    pub fn string(&mut self) -> Result<String> {
        let (bytes, wide) = self.string_bytes()?;
        if wide {
            let units = bytes
                .chunks_exact(2)
                .map(|b| u16::from_le_bytes([b[0], b[1]]));
            String::from_utf16(&units.collect::<Vec<_>>()).map_err(|e| e.to_string())
        } else {
            Ok(bytes.iter().map(|&b| char::from(b)).collect())
        }
    }
}
