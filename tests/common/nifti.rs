//! Reads a NIfTI file by the places of the standard, and not with the code of
//! the program.

use std::path::Path;

type Vector = [f64; 3];

pub struct Nifti {
    pub bytes: Vec<u8>,
    pub size: [usize; 3],
}

impl Nifti {
    pub fn short(&self, at: usize) -> i16 {
        i16::from_le_bytes(self.bytes[at..at + 2].try_into().unwrap())
    }

    pub fn real(&self, at: usize) -> f64 {
        f64::from(f32::from_le_bytes(
            self.bytes[at..at + 4].try_into().unwrap(),
        ))
    }

    pub fn read(path: &Path) -> Self {
        Self::of(std::fs::read(path).expect("the NIfTI file"))
    }

    pub fn of(bytes: Vec<u8>) -> Self {
        let mut file = Self {
            bytes,
            size: [0; 3],
        };
        assert_eq!(file.bytes[..4], 348_i32.to_le_bytes());
        assert_eq!(file.bytes[344..352], *b"n+1\0\0\0\0\0");
        assert_eq!(file.short(40), 3);
        assert_eq!(file.real(108), 352.0);
        file.size = [42, 44, 46].map(|at| file.short(at) as usize);
        let each = match file.short(70) {
            4 | 512 => 2,
            16 => 4,
            other => panic!("datatype {other}"),
        };
        assert_eq!(file.short(72), each * 8);
        let voxels: usize = file.size.iter().product();
        assert_eq!(file.bytes.len(), 352 + voxels * each as usize);
        file
    }

    /// With the scale of the header.
    pub fn values(&self) -> Vec<f64> {
        let kind = self.short(70);
        let (slope, inter) = (self.real(112), self.real(116));
        self.bytes[352..]
            .chunks_exact(if kind == 16 { 4 } else { 2 })
            .map(|one| match kind {
                4 => f64::from(i16::from_le_bytes([one[0], one[1]])),
                512 => f64::from(u16::from_le_bytes([one[0], one[1]])),
                _ => f64::from(f32::from_le_bytes([one[0], one[1], one[2], one[3]])),
            })
            .map(|raw| raw * slope + inter)
            .collect()
    }

    /// Where a voxel is, by the matrix: right, front and head.
    pub fn by_matrix(&self, voxel: [usize; 3]) -> Vector {
        std::array::from_fn(|row| {
            let part = |column: usize| self.real(280 + 16 * row + 4 * column);
            (0..3).map(|i| part(i) * voxel[i] as f64).sum::<f64>() + part(3)
        })
    }

    /// The same by the quaternion, with the formula of the standard.
    pub fn by_quaternion(&self, voxel: [usize; 3]) -> Vector {
        let [b, c, d] = [256, 260, 264].map(|at| self.real(at));
        let a = (1.0 - b * b - c * c - d * d).max(0.0).sqrt();
        let first = [
            a * a + b * b - c * c - d * d,
            2.0 * (b * c - a * d),
            2.0 * (b * d + a * c),
        ];
        let second = [
            2.0 * (b * c + a * d),
            a * a + c * c - b * b - d * d,
            2.0 * (c * d - a * b),
        ];
        let third = [
            2.0 * (b * d - a * c),
            2.0 * (c * d + a * b),
            a * a + d * d - c * c - b * b,
        ];
        let way = [1.0, 1.0, self.real(76)];
        let moved = [first, second, third].map(|turn| {
            (0..3)
                .map(|i| turn[i] * way[i] * self.real(80 + 4 * i) * voxel[i] as f64)
                .sum::<f64>()
        });
        std::array::from_fn(|row| moved[row] + self.real(268 + 4 * row))
    }
}
