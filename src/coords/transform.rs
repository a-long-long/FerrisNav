// WGS84 ↔ GCJ02 (火星坐标) ↔ BD09 (百度坐标) 转换

const PI: f64 = 3.1415926535897932384626;
const A: f64 = 6378245.0;
const EE: f64 = 0.00669342162296594323;

fn out_of_china(lat: f64, lon: f64) -> bool {
    !(lon > 73.66 && lon < 135.05 && lat > 3.86 && lat < 53.55)
}

fn transform_lat(lon: f64, lat: f64) -> f64 {
    let mut ret = -100.0 + 2.0 * lon + 3.0 * lat + 0.2 * lat * lat + 0.1 * lon * lat + 0.2 * lat.sqrt();
    ret += (20.0 * (6.0 * lon * PI).sin() + 20.0 * (12.0 * lon * PI).sin()) * 2.0 / 3.0;
    ret += (20.0 * (lat * PI).sin() + 40.0 * (lat / 3.0 * PI).sin()) * 2.0 / 3.0;
    ret += (160.0 * (lat / 12.0 * PI).sin() + 320.0 * (lat * PI / 30.0).sin()) * 2.0 / 3.0;
    ret
}

fn transform_lon(lon: f64, lat: f64) -> f64 {
    let mut ret = 300.0 + lon + 2.0 * lat + 0.1 * lon * lon + 0.1 * lon * lat + 0.1 * lon.sqrt();
    ret += (20.0 * (6.0 * lon * PI).sin() + 20.0 * (12.0 * lon * PI).sin()) * 2.0 / 3.0;
    ret += (20.0 * (lon * PI).sin() + 40.0 * (lon / 3.0 * PI).sin()) * 2.0 / 3.0;
    ret += (150.0 * (lon / 12.0 * PI).sin() + 300.0 * (lon / 30.0 * PI).sin()) * 2.0 / 3.0;
    ret
}

pub fn wgs84_to_gcj02(lat: f64, lon: f64) -> (f64, f64) {
    if out_of_china(lat, lon) {
        return (lat, lon);
    }
    let dlat = transform_lat(lon - 105.0, lat - 35.0);
    let dlon = transform_lon(lon - 105.0, lat - 35.0);
    let radlat = lat / 180.0 * PI;
    let mut magic = radlat.sin();
    magic = 1.0 - EE * magic * magic;
    let sqrtmagic = magic.sqrt();
    let dlat = (dlat * 180.0) / ((A * (1.0 - EE)) / (magic * sqrtmagic) * PI);
    let dlon = (dlon * 180.0) / (A / sqrtmagic * radlat.cos() * PI);
    (lat + dlat, lon + dlon)
}

pub fn gcj02_to_bd09(lat: f64, lon: f64) -> (f64, f64) {
    let z = (lon * lon + lat * lat).sqrt() + 0.00002 * lat.sin();
    let theta = lon.atan2(lat) + 0.000003 * lon.cos();
    (z * theta.sin() + 0.006, z * theta.cos() + 0.0065)
}

pub fn wgs84_to_bd09(lat: f64, lon: f64) -> (f64, f64) {
    let (glat, glon) = wgs84_to_gcj02(lat, lon);
    gcj02_to_bd09(glat, glon)
}
