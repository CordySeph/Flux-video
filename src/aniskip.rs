use serde::Deserialize;

#[derive(Deserialize, Debug, Clone)]
pub struct SkipTime {
    pub interval: Interval,
    #[serde(rename = "skipType")]
    pub skip_type: String,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Interval {
    #[serde(rename = "startTime")]
    pub start_time: f64,
    #[serde(rename = "endTime")]
    pub end_time: f64,
}

#[derive(Deserialize, Debug)]
pub struct AniSkipResponse {
    pub found: bool,
    pub results: Vec<SkipTime>,
}

pub async fn fetch_skip_times(mal_id: u32, episode: u32) -> anyhow::Result<Vec<SkipTime>> {
    let url = format!(
        "https://api.aniskip.com/v1/skip-times/{}/{}?types[]=op&types[]=ed",
        mal_id, episode
    );

    let client = reqwest::Client::new();
    let response: AniSkipResponse = client.get(url)
        .send()
        .await?
        .json()
        .await?;

    if response.found {
        Ok(response.results)
    } else {
        Ok(vec![])
    }
}
