// SPDX-FileCopyrightText: Copyright Logically Magic Inc. <hello@logicallymagic.com>
// SPDX-FileCopyrightText: Copyright Hamid Jahanzad <Hamid@Jahanzad.com>
// SPDX-FileCopyrightText: Copyright Contributors to the Real8:Geo
// SPDX-License-Identifier: Apache-2.0

//! Deployment place profile (`DESIGN.md` section 3 - operator data).
//!
//! Schools and malls are operator-provisioned rows, not code constants: a new
//! board or a refreshed catchment list is data an operator loads. The seed
//! files are compiled in so an operator can apply them from a fresh
//! environment, and the apply is idempotent so a later operator edit survives a
//! re-seed. The source assets are the original Real8 school and Ontario mall
//! lists; the parser is the same CSV contract.

/// The embedded school list.
pub const SEED_SCHOOLS: &str = include_str!("../seed/schools.csv");

/// The embedded mall list.
pub const SEED_MALLS: &str = include_str!("../seed/malls_ontario.csv");

/// One school row parsed from the seed list.
#[derive(Debug, Clone, PartialEq)]
pub struct SeedSchool {
    /// Stable school number from the source list.
    pub number: String,
    /// School name.
    pub name: String,
    /// School board or level code.
    pub level: String,
    /// Language code from the source list.
    pub language: String,
    /// Grade range from the source list.
    pub grades: String,
    /// School type code from the source list.
    pub kind: String,
    /// Published score from the source list.
    pub score: f64,
    /// Latitude in degrees.
    pub latitude: f64,
    /// Longitude in degrees.
    pub longitude: f64,
}

/// The parsed school list with the rows the service could not place.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SchoolSeed {
    /// Rows with a usable coordinate.
    pub rows: Vec<SeedSchool>,
    /// Rows the source list leaves without a coordinate.
    pub skipped: usize,
}

/// One mall row parsed from the seed list.
#[derive(Debug, Clone, PartialEq)]
pub struct SeedMall {
    /// Store count from the source list.
    pub stores: i32,
    /// Mall name.
    pub name: String,
    /// Street address.
    pub address: String,
    /// Latitude in degrees.
    pub latitude: f64,
    /// Longitude in degrees.
    pub longitude: f64,
}

/// Split one CSV line, honouring quoted fields.
fn split_csv(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                current.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => {
                fields.push(current.trim().to_string());
                current = String::new();
            }
            _ => current.push(c),
        }
    }
    fields.push(current.trim().to_string());
    fields
}

/// Parse a finite coordinate within its legal range.
fn parse_coordinate(text: &str, limit: f64, what: &str) -> Result<f64, String> {
    let value: f64 = text
        .trim()
        .parse()
        .map_err(|_| format!("seed: '{text}' is not a {what}"))?;
    if !value.is_finite() || value.abs() > limit {
        return Err(format!("seed: {what} {value} is out of range"));
    }
    Ok(value)
}

/// Parse the embedded school list.
///
/// The CSV header is `Level,Number,Latitude,Longitude,Name,Language,Grade,Type,score`.
/// The source list leaves a small number of rows without a coordinate; a row
/// the service cannot place on the map is skipped and counted, never defaulted
/// to a made-up position.
///
/// # Errors
/// Returns a message when a row does not split into nine fields, a coordinate
/// is out of range, or the score is not a number.
pub fn schools(csv: &str) -> Result<SchoolSeed, String> {
    let mut seed = SchoolSeed::default();
    for (index, line) in csv.lines().enumerate() {
        if line.trim().is_empty() || index == 0 {
            continue;
        }
        let fields = split_csv(line);
        if fields.len() != 9 {
            return Err(format!(
                "school seed line {}: expected 9 fields, found {}",
                index + 1,
                fields.len()
            ));
        }
        if fields[2].is_empty() || fields[3].is_empty() {
            seed.skipped += 1;
            continue;
        }
        let score: f64 = fields[8]
            .parse()
            .map_err(|_| format!("school seed line {}: bad score", index + 1))?;
        seed.rows.push(SeedSchool {
            level: fields[0].clone(),
            number: fields[1].clone(),
            latitude: parse_coordinate(&fields[2], 90.0, "latitude")?,
            longitude: parse_coordinate(&fields[3], 180.0, "longitude")?,
            name: fields[4].clone(),
            language: fields[5].clone(),
            grades: fields[6].clone(),
            kind: fields[7].clone(),
            score,
        });
    }
    Ok(seed)
}

/// Parse the embedded mall list.
///
/// The CSV header is `Stores,Name,Address,Latitude,Longitude`. The quoted
/// address contains commas and is split by the quoted-field parser.
///
/// # Errors
/// Returns a message when a row does not split into five fields or a
/// coordinate is out of range.
pub fn malls(csv: &str) -> Result<Vec<SeedMall>, String> {
    let mut rows = Vec::new();
    for (index, line) in csv.lines().enumerate() {
        if line.trim().is_empty() || index == 0 {
            continue;
        }
        let fields = split_csv(line);
        if fields.len() != 5 {
            return Err(format!(
                "mall seed line {}: expected 5 fields, found {}",
                index + 1,
                fields.len()
            ));
        }
        let stores: i32 = fields[0]
            .parse()
            .map_err(|_| format!("mall seed line {}: bad store count", index + 1))?;
        rows.push(SeedMall {
            stores,
            name: fields[1].clone(),
            address: fields[2].clone(),
            latitude: parse_coordinate(&fields[3], 90.0, "latitude")?,
            longitude: parse_coordinate(&fields[4], 180.0, "longitude")?,
        });
    }
    Ok(rows)
}

/// Parse the embedded schools.
///
/// # Errors
/// Returns a message when the embedded asset does not parse.
pub fn school_profile() -> Result<SchoolSeed, String> {
    schools(SEED_SCHOOLS)
}

/// Parse the embedded malls.
///
/// # Errors
/// Returns a message when the embedded asset does not parse.
pub fn mall_profile() -> Result<Vec<SeedMall>, String> {
    malls(SEED_MALLS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_school_list_parses() {
        let seed = school_profile().expect("embedded school list is valid");
        assert!(seed.rows.len() > 4000);
        assert!(seed.rows.iter().all(|r| r.latitude.abs() <= 90.0));
        assert!(seed.rows.iter().all(|r| r.longitude.abs() <= 180.0));
        assert!(
            seed.skipped > 0,
            "the source list leaves some rows unplaced"
        );
    }

    #[test]
    fn a_row_without_a_coordinate_is_skipped() {
        let seed = schools(
            "Level,Number,Latitude,Longitude,Name,Language,Grade,Type,score\n\
             1,1,,,No Place,2,JK-6,0,0\n\
             1,2,43.5,-79.5,Placed,2,JK-6,0,9\n",
        )
        .expect("rows parse");
        assert_eq!(seed.rows.len(), 1);
        assert_eq!(seed.skipped, 1);
        assert_eq!(seed.rows[0].name, "Placed");
    }

    #[test]
    fn the_embedded_mall_list_parses() {
        let rows = mall_profile().expect("embedded mall list is valid");
        assert!(rows.len() > 700);
        // The address field contains commas and must stay one field.
        assert!(rows.iter().any(|r| r.address.contains(", ON ")));
    }

    #[test]
    fn a_quoted_address_keeps_its_commas() {
        let row = malls(
            "Stores,Name,Address,Latitude,Longitude\n"
                .to_string()
                .as_str(),
        )
        .expect("header only parses");
        assert!(row.is_empty());
        let parsed = malls(
            "Stores,Name,Address,Latitude,Longitude\n\
             10,Demo Mall,\"1 King St, Toronto, ON M5H 1A1, Canada\",43.65,-79.38\n",
        )
        .expect("quoted row parses");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].address, "1 King St, Toronto, ON M5H 1A1, Canada");
        assert_eq!(parsed[0].stores, 10);
    }

    #[test]
    fn an_out_of_range_coordinate_is_refused() {
        let parsed = malls(
            "Stores,Name,Address,Latitude,Longitude\n\
             10,Demo,X,95.0,-79.38\n",
        );
        assert!(parsed.is_err());
    }

    #[test]
    fn a_short_row_is_refused() {
        let parsed =
            schools("Level,Number,Latitude,Longitude,Name,Language,Grade,Type,score\n1,2\n");
        assert!(parsed.is_err());
    }
}
