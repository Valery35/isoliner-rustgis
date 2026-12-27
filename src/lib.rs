// Isoliner для RustGIS.
// Copyright (C) 2026 ООО «Информ++». Лицензия Apache 2.0.
// SPDX-License-Identifier: Apache-2.0

//! Isoliner для RustGIS - расширение-процесс RustGIS на крейте
//! `rustgis-kit`. Инструменты модуля QGIS Isoliner считаются здесь
//! по тем же описаниям (`fixtures/tools.json`) и сверяются с прогонами
//! модуля (`fixtures/tool_runs.json`).

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod declus;
pub mod dem_fetch;
pub mod dem_merge;
pub mod demo_section;
pub mod isolines;
pub mod mba;
pub mod demo_fields;
pub mod section;
pub mod section_inter;
pub mod topo_flow;
pub mod topo_ext;
pub mod topo_form;
pub mod topo_break;
pub mod topo_gauge;
pub mod topo_prep;
mod topobase;
pub mod topo_t2r;
pub mod variogram_map;
pub mod volumes;
pub mod density;
pub mod drillhole;
pub mod field_format;
pub mod fractal;
pub mod geodemo;
pub mod geotiff;
pub mod hydro;
pub mod kb2d;
pub mod krige;
pub mod mincurv;
pub mod npy_rng;
mod about;
mod guide;
mod attitude;
mod form;
mod lineaments;
mod native;
mod model_manifest;
mod survey_sections;
pub mod fold;
pub mod landxml;
pub mod numpy;
pub mod points;
pub mod product;
pub mod pyfmt;
pub mod raster_cmd;
pub mod report;
pub mod subsidence;
pub mod tools;
pub mod topo_surface;
pub mod validate;
pub mod vgtable;
pub mod warp;
// константы NumPy как есть, со всеми знаками исходника
#[allow(clippy::excessive_precision, clippy::unreadable_literal)]
pub mod ziggurat;
mod output;
pub mod session;
