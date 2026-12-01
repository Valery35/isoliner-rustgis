// Isoliner для RustGIS.
// Copyright (C) 2026 ООО «Информ++». Лицензия Apache 2.0.
// SPDX-License-Identifier: Apache-2.0

//! Чтение и запись одноканального GeoTIFF для растровых команд.
//!
//! RustGIS выгружает растровый слой командой `share.exportRaster` в
//! GeoTIFF float32 (Deflate, предиктор 3), выход добавляется обратно
//! `layer.addData`. Привязка не разбирается, а переносится тегами
//! GeoTIFF как есть: выходной грид совпадает с входным ячейка в ячейку.
//! Из тегов берётся только размер ячейки для расчёта.

use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::Path;

use tiff::decoder::{Decoder, DecodingResult};
use tiff::encoder::{Compression, DeflateLevel, TiffEncoder, colortype};
use tiff::tags::Tag;

/// Теги привязки GeoTIFF, переносимые на выход.
const GEO_F64: [Tag; 3] = [
    Tag::ModelPixelScaleTag,
    Tag::ModelTiepointTag,
    Tag::ModelTransformationTag,
];

/// Растр одного канала с привязкой входного файла.
#[derive(Debug, Clone)]
pub struct Grid {
    pub width: usize,
    pub height: usize,
    /// Значения по строкам сверху вниз; nodata и NaN - `None` в [`Grid::mask`].
    pub z: Vec<f64>,
    /// `true` - ячейка без данных.
    pub mask: Vec<bool>,
    /// Размер ячейки по X и по Y, единицы системы растра.
    pub cell: (f64, f64),
    pub nodata: Option<f64>,
    geo_f64: Vec<(Tag, Vec<f64>)>,
    geo_keys: Option<Vec<u16>>,
    geo_doubles: Option<Vec<f64>>,
    geo_ascii: Option<String>,
}

impl Grid {
    pub fn epsg(&self) -> Option<u16> {
        let keys = self.geo_keys.as_ref()?.get(4..)?;
        keys.chunks_exact(4)
            .find(|k| k[0] == 3072 && k[1] == 0 && k[2] == 1)
            .or_else(|| {
                keys.chunks_exact(4)
                    .find(|k| k[0] == 2048 && k[1] == 0 && k[2] == 1)
            })
            .map(|k| k[3])
            .filter(|&v| v != 32767 && v != 0)
    }

    pub fn set_utm(&mut self, epsg: u16) {
        self.geo_keys = Some(vec![
            1, 1, 0, 4, 1024, 0, 1, 1, 1025, 0, 1, 1, 3072, 0, 1, epsg, 3076, 0, 1, 9001,
        ]);
    }

    pub(crate) fn copy_crs_from(&mut self, source: &Self) {
        self.geo_keys.clone_from(&source.geo_keys);
        self.geo_doubles.clone_from(&source.geo_doubles);
        self.geo_ascii.clone_from(&source.geo_ascii);
    }

    pub(crate) fn set_layer_crs(&mut self, collection: &serde_json::Value) -> Result<(), String> {
        // RustGIS omits the GeoJSON crs member for ordinary WGS 84.
        let name = collection.pointer("/crs/properties/name").and_then(|v| v.as_str())
            .unwrap_or("EPSG:4326");
        let epsg = name.rsplit([':', '/']).next().and_then(|s| s.parse::<u16>().ok())
            .filter(|&n| n != 0 && n != 32767 && name.to_ascii_uppercase().contains("EPSG"))
            .ok_or_else(|| format!("Cannot encode the layer CRS in GeoTIFF: {name}"))?;
        // Geographic 2D and 3D CRS codes from the EPSG geodetic_crs table in PROJ.
        let geographic = matches!(epsg,
            3819 | 3821 | 3823..=3824 | 3888..=3889 | 3906 | 4001..=4025 | 4027..=4036
            | 4040..=4047 | 4052..=4055 | 4074..=4075 | 4080..=4081 | 4120..=4176 | 4178..=4185
            | 4188..=4216 | 4218..=4289 | 4291..=4304 | 4306..=4319 | 4322 | 4324 | 4326..=4327
            | 4329 | 4339 | 4341 | 4343 | 4345 | 4347 | 4349 | 4351 | 4353 | 4355 | 4357 | 4359
            | 4361 | 4363 | 4365 | 4367 | 4369 | 4371 | 4373 | 4375 | 4377 | 4379 | 4381 | 4383
            | 4386 | 4388 | 4463 | 4466 | 4469..=4470 | 4472 | 4475 | 4480 | 4482..=4483 | 4490
            | 4555 | 4557..=4558 | 4600..=4646 | 4657..=4765 | 4801..=4811 | 4813..=4821
            | 4823..=4824 | 4883 | 4885 | 4887 | 4889 | 4891 | 4893 | 4895 | 4898 | 4900..=4904
            | 4907 | 4909 | 4921 | 4923 | 4925 | 4927 | 4929 | 4931 | 4933 | 4935 | 4937 | 4939
            | 4941 | 4943 | 4945 | 4947 | 4949 | 4951 | 4953 | 4955 | 4957 | 4959 | 4961 | 4963
            | 4965 | 4967 | 4969 | 4971 | 4973 | 4975 | 4977 | 4979 | 4981 | 4983 | 4985 | 4987
            | 4989 | 4991 | 4993 | 4995 | 4997 | 4999 | 5012..=5013 | 5132 | 5228..=5229 | 5233
            | 5245..=5246 | 5251..=5252 | 5263..=5264 | 5323..=5324 | 5340 | 5342 | 5353..=5354
            | 5359..=5360 | 5364..=5365 | 5370..=5373 | 5380..=5381 | 5392..=5393 | 5451 | 5464
            | 5467 | 5488..=5489 | 5524 | 5527 | 5545..=5546 | 5560..=5561 | 5592..=5593 | 5681
            | 5830 | 5885..=5886 | 6134..=6135 | 6207 | 6310..=6311 | 6318..=6319 | 6321..=6322
            | 6324..=6325 | 6364..=6365 | 6667..=6668 | 6705..=6706 | 6782..=6783 | 6881..=6883
            | 6892 | 6894 | 6979..=6980 | 6982..=6983 | 6986..=6987 | 6989..=6990 | 7034..=7042
            | 7072..=7073 | 7084..=7088 | 7133 | 7135..=7136 | 7138..=7139 | 7372..=7373 | 7657
            | 7659 | 7661 | 7663 | 7665 | 7678 | 7680 | 7682..=7683 | 7685..=7686 | 7797..=7798
            | 7816 | 7843..=7844 | 7880..=7881 | 7885..=7886 | 7900..=7912 | 7915 | 7917 | 7919
            | 7921 | 7923 | 7925 | 7927 | 7929 | 7931 | 8042..=8043 | 8085..=8086 | 8231..=8232
            | 8235 | 8237 | 8239..=8240 | 8244 | 8246 | 8248..=8249 | 8251..=8252 | 8254..=8255
            | 8351 | 8399 | 8403 | 8426..=8428 | 8430..=8431 | 8449 | 8542 | 8544..=8545
            | 8684..=8685 | 8694 | 8698..=8699 | 8817..=8818 | 8860 | 8888 | 8899..=8902
            | 8906..=8907 | 8916 | 8918 | 8920 | 8922 | 8924 | 8926 | 8928 | 8930 | 8932 | 8934
            | 8936 | 8938 | 8940 | 8942 | 8944 | 8946 | 8948..=8949 | 8972..=9000 | 9002..=9003
            | 9005..=9006 | 9008..=9009 | 9011..=9014 | 9016..=9019 | 9053..=9057 | 9059..=9069
            | 9071..=9072 | 9074..=9075 | 9139..=9140 | 9147..=9148 | 9152..=9153 | 9183..=9184
            | 9248 | 9251 | 9253 | 9267 | 9293..=9294 | 9299 | 9308..=9309 | 9332..=9333 | 9364
            | 9372 | 9379..=9380 | 9384 | 9403 | 9453 | 9469..=9470 | 9474..=9475 | 9546..=9547
            | 9695..=9696 | 9701..=9702 | 9739 | 9754..=9755 | 9758 | 9763 | 9776..=9779
            | 9781..=9784 | 9866 | 9871 | 9893 | 9939 | 9964 | 9969 | 9974 | 9989..=9990 | 10158
            | 10175 | 10177..=10178 | 10185 | 10191 | 10196 | 10204 | 10209 | 10214 | 10219
            | 10224 | 10229 | 10237 | 10249 | 10252 | 10256 | 10260 | 10265 | 10268 | 10272
            | 10277 | 10283..=10284 | 10298..=10300 | 10304..=10305 | 10307 | 10309..=10312
            | 10327..=10328 | 10345..=10346 | 10413..=10414 | 10468 | 10474..=10475
            | 10570..=10571 | 10605..=10606 | 10623 | 10628 | 10635..=10636 | 10638..=10639
            | 10670..=10673 | 10689..=10690 | 10724..=10725 | 10735..=10736 | 10738..=10739
            | 10758 | 10761..=10762 | 10780..=10781 | 10784..=10785 | 10790..=10791
            | 10799..=10800 | 10806..=10807 | 10830..=10831 | 10849 | 10860 | 10874..=10875
            | 10891..=10892 | 10898 | 10909..=10910 | 10940..=10941 | 10951..=10952
            | 10955..=10956 | 10958..=10959 | 10967..=10968 | 11042..=11043 | 20033
            | 20040..=20041 | 20045..=20046
        );
        let (model, key) = if geographic { (2, 2048) } else { (1, 3072) };
        self.geo_keys = Some(vec![1, 1, 0, 3, 1024, 0, 1, model, 1025, 0, 1, 1, key, 0, 1, epsg]);
        Ok(())
    }

    pub fn same_crs(&self, other: &Self) -> bool {
        match (self.epsg(), other.epsg()) {
            (Some(a), Some(b)) => a == b,
            _ => {
                self.geo_keys == other.geo_keys
                    && self.geo_ascii == other.geo_ascii
                    && self.geo_doubles == other.geo_doubles
            }
        }
    }

    pub(crate) fn is_north_up(&self) -> bool {
        self.cell.0.is_finite() && self.cell.1.is_finite()
            && self.cell.0 > 0. && self.cell.1 > 0.
            && !self.geo_f64.iter().any(|(tag, _)| *tag == Tag::ModelTransformationTag)
    }

    pub fn same_grid(&self, other: &Self) -> bool {
        self.width == other.width && self.height == other.height && self.geo_f64 == other.geo_f64
    }

    /// Привязка: координаты левого верхнего угла растра (X, Y).
    /// Tiepoint может быть не в (0,0): тогда начало пересчитывается.
    pub fn origin(&self) -> (f64, f64) {
        let get = |t: Tag| self.geo_f64.iter().find(|(k, _)| *k == t).map(|(_, v)| v);
        if let Some(tp) = get(Tag::ModelTiepointTag).filter(|tp| tp.len() >= 6) {
            let (i, j, x, y) = (tp[0], tp[1], tp[3], tp[4]);
            return (x - i * self.cell.0, y + j * self.cell.1);
        }
        if let Some(m) = get(Tag::ModelTransformationTag).filter(|m| m.len() >= 8) {
            return (m[3], m[7]);
        }
        (0.0, 0.0)
    }

    /// Новый растр с привязкой: левый нижний угол `(xmin, ymin)`,
    /// квадратная ячейка `cell`. Верх севера - `ymin + height*cell`.
    pub fn from_geotransform(width: usize, height: usize, xmin: f64, ymin: f64, cell: f64) -> Self {
        let size = width * height;
        Self {
            width,
            height,
            z: vec![0.0; size],
            mask: vec![false; size],
            cell: (cell, cell),
            nodata: None,
            geo_f64: vec![
                (Tag::ModelPixelScaleTag, vec![cell, cell, 0.0]),
                (
                    Tag::ModelTiepointTag,
                    vec![0.0, 0.0, 0.0, xmin, ymin + height as f64 * cell, 0.0],
                ),
            ],
            geo_keys: None,
            geo_doubles: None,
            geo_ascii: None,
        }
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Прочитать первый канал GeoTIFF.
pub fn read(path: &Path) -> Result<Grid, String> {
    let file = File::open(path).map_err(err)?;
    let mut d = Decoder::new(BufReader::new(file)).map_err(err)?;
    let (w, h) = d.dimensions().map_err(err)?;
    let (w, h) = (w as usize, h as usize);
    let spp = d
        .find_tag_unsigned::<u16>(Tag::SamplesPerPixel)
        .map_err(err)?
        .unwrap_or(1)
        .max(1) as usize;
    let mut geo_f64 = Vec::new();
    for t in GEO_F64 {
        if d.find_tag(t).map_err(err)?.is_some() {
            geo_f64.push((t, d.get_tag_f64_vec(t).map_err(err)?));
        }
    }
    let geo_keys = match d.find_tag(Tag::GeoKeyDirectoryTag).map_err(err)? {
        Some(_) => Some(d.get_tag_u16_vec(Tag::GeoKeyDirectoryTag).map_err(err)?),
        None => None,
    };
    let geo_doubles = match d.find_tag(Tag::GeoDoubleParamsTag).map_err(err)? {
        Some(_) => Some(d.get_tag_f64_vec(Tag::GeoDoubleParamsTag).map_err(err)?),
        None => None,
    };
    let geo_ascii = match d.find_tag(Tag::GeoAsciiParamsTag).map_err(err)? {
        Some(_) => Some(
            d.get_tag_ascii_string(Tag::GeoAsciiParamsTag)
                .map_err(err)?,
        ),
        None => None,
    };
    let nodata = match d.find_tag(Tag::GdalNodata).map_err(err)? {
        Some(_) => d
            .get_tag_ascii_string(Tag::GdalNodata)
            .map_err(err)?
            .trim_matches(char::from(0))
            .trim()
            .parse::<f64>()
            .ok(),
        None => None,
    };
    let all: Vec<f64> = match d.read_image().map_err(err)? {
        DecodingResult::F32(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::F64(v) => v,
        DecodingResult::U8(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::U16(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::U32(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::I8(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::I16(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::I32(v) => v.into_iter().map(f64::from).collect(),
        _ => return Err("unsupported GeoTIFF sample type".into()),
    };
    if all.len() < w * h * spp {
        return Err("GeoTIFF holds fewer pixels than its size".into());
    }
    let z: Vec<f64> = all.iter().step_by(spp).take(w * h).copied().collect();
    // nodata как у GDAL: ячейка равна значению nodata, иначе не число
    let mask = z
        .iter()
        .map(|&v| match nodata {
            Some(nd) => v == nd || (nd.is_nan() && v.is_nan()),
            None => !v.is_finite(),
        })
        .collect();
    let cell = cell_size(&geo_f64).ok_or("GeoTIFF has no pixel size")?;
    Ok(Grid {
        width: w,
        height: h,
        z,
        mask,
        cell,
        nodata,
        geo_f64,
        geo_keys,
        geo_doubles,
        geo_ascii,
    })
}

/// Размер ячейки по ModelPixelScale, иначе по матрице ModelTransformation.
fn cell_size(tags: &[(Tag, Vec<f64>)]) -> Option<(f64, f64)> {
    let get = |t: Tag| tags.iter().find(|(k, _)| *k == t).map(|(_, v)| v);
    if let Some(s) = get(Tag::ModelPixelScaleTag).filter(|s| s.len() >= 2) {
        return Some((s[0].abs(), s[1].abs()));
    }
    let m = get(Tag::ModelTransformationTag).filter(|m| m.len() >= 8)?;
    Some((m[0].hypot(m[4]), m[1].hypot(m[5])))
}

/// Записать массив той же сетки, что у `like`, в GeoTIFF float32 с
/// привязкой `like` и значением nodata `nodata`.
pub fn write_like(path: &Path, like: &Grid, data: &[f32], nodata: f64) -> Result<(), String> {
    if data.len() != like.width * like.height {
        return Err("raster size does not match its grid".into());
    }
    let file = File::create(path).map_err(err)?;
    let mut enc = TiffEncoder::new(BufWriter::new(file))
        .map_err(err)?
        .with_compression(Compression::Deflate(DeflateLevel::Balanced));
    let mut img = enc
        .new_image::<colortype::Gray32Float>(like.width as u32, like.height as u32)
        .map_err(err)?;
    {
        let e = img.encoder();
        for (t, v) in &like.geo_f64 {
            e.write_tag(*t, &v[..]).map_err(err)?;
        }
        if let Some(k) = &like.geo_keys {
            e.write_tag(Tag::GeoKeyDirectoryTag, &k[..]).map_err(err)?;
        }
        if let Some(v) = &like.geo_doubles {
            e.write_tag(Tag::GeoDoubleParamsTag, &v[..]).map_err(err)?;
        }
        if let Some(s) = &like.geo_ascii {
            e.write_tag(Tag::GeoAsciiParamsTag, s.as_str())
                .map_err(err)?;
        }
        e.write_tag(Tag::GdalNodata, format_nodata(nodata).as_str())
            .map_err(err)?;
    }
    img.write_data(data).map_err(err)
}

/// Значение nodata текстом, как пишет GDAL: целое без точки.
fn format_nodata(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

/// Квадратная ячейка с относительным допуском `tol` (`topo_flow.square_cell`
/// модуля): среднее из размеров по X и Y, иначе оба размера для отказа.
pub fn square_cell(cell: (f64, f64), tol: f64) -> Result<f64, (f64, f64)> {
    let (cx, cy) = cell;
    if cx <= 0.0 || cy <= 0.0 {
        return Err(cell);
    }
    let rel = (cx - cy).abs() / cx.max(cy);
    if rel > tol {
        return Err(cell);
    }
    Ok(0.5 * (cx + cy))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_cell_tolerance() {
        assert_eq!(square_cell((15.0, 15.0), 1e-3), Ok(15.0));
        // растр 0.1999974 на 0.2000043 м проходит, как в модуле с 5.13.45
        assert!(square_cell((0.1999974, 0.2000043), 1e-3).is_ok());
        assert!(square_cell((10.0, 15.0), 1e-3).is_err());
        assert_eq!(format_nodata(-9999.0), "-9999");
    }
}
