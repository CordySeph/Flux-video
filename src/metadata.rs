use regex::Regex;

pub struct VideoMetadata {
    pub episode: Option<u32>,
}

pub fn parse_filename(filename: &str) -> VideoMetadata {
    // Very simple episode parser: looks for " - 01 ", " Ep 01", or just " 01 "
    let re = Regex::new(r"(?i)(?:^|[\s\-\[])(\d{1,3})(?:[\s\-\]]|$)").unwrap();
    
    let episode = re.captures(filename)
        .and_then(|cap| cap.get(1))
        .and_then(|m| m.as_str().parse::<u32>().ok());

    VideoMetadata {
        episode,
    }
}
