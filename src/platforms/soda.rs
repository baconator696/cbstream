use {
    crate::{config::Settings, e, o, platforms::Platform, s, stream, util},
    std::{
        collections::HashMap,
        sync::{Arc, OnceLock},
        *,
    },
};
type Res<T> = Result<T, Box<dyn error::Error>>;

pub fn add_platform_headers(mut headers: HashMap<String, String>) -> Res<HashMap<String, String>> {
    let platform_headers = util::create_headers(serde_json::json!({
        "referer": "https://www.camsoda.com/",
    }))
    .map_err(s!())?;
    headers.extend(platform_headers);
    Ok(headers)
}

static REGEX_GET: OnceLock<Arc<regex::Regex>> = OnceLock::new();
pub fn get_playlist(
    username: &str,
    settings: Arc<Settings>,
) -> Res<(Option<String>, Option<String>)> {
    let headers = util::create_headers(serde_json::json!({
        "user-agent": &settings.user_agent,
    }))
    .map_err(s!())?;
    let headers = add_platform_headers(headers).map_err(s!())?;
    // get model playlist link
    let url = format!("https://www.camsoda.com/{}", username);
    let html = util::get_retry(&url, 1, Some(&headers)).map_err(s!())?;
    let re: &Arc<regex::Regex> =
        REGEX_GET.get_or_init(|| regex::Regex::new(r#""stream":[^\}]+\}"#).unwrap().into());

    let json_string = re
        .find_iter(&html)
        .find_map(|m| (m.as_str().contains("edge_servers")).then_some(m.as_str()));
    if json_string == None {
        return Err("regex match: html parsing error").map_err(s!())?;
    }
    let json_string = json_string.ok_or_else(o!())?;
    let json: serde_json::Value =
        match serde_json::from_str(&format!("{{{}}}", json_string)).map_err(e!()) {
            Ok(r) => r,
            Err(e) => {
                let mut json_raw = json_string.to_string();
                if !env::var("DEBUG").is_ok() {
                    json_raw.truncate(100);
                }
                let err = format!("{}: {}", e, json_raw);
                return Err(err)?;
            }
        };
    let json = json.get("stream").ok_or_else(o!())?;
    let hostname_array = json
        .get("edge_servers")
        .and_then(|v| v.as_array())
        .ok_or_else(o!())?;
    if hostname_array.len() == 0 {
        return Ok((None, None));
    }
    let hostname = hostname_array[0].as_str().ok_or_else(o!())?;
    let stream_name = json
        .get("stream_name")
        .and_then(|v| v.as_str())
        .ok_or_else(o!())?;
    let token = json
        .get("token")
        .and_then(|v| v.as_str())
        .ok_or_else(o!())?;
    let playlist_url = format!(
        "https://{}/{}_v1/index.ll.m3u8?multitrack=true&filter=tracks:v4v3v2v1a1a2&token={}",
        hostname, stream_name, token
    );
    // get playlist of resolutions
    let playlist = util::get_retry(&playlist_url, 1, Some(&headers)).map_err(s!())?;
    for line in playlist.lines() {
        if line.len() < 5 || &line[..1] == "#" {
            continue;
        }
        return Ok((Some(line.into()), None));
    }
    Ok((None, None))
}
static REGEX_PARSE: OnceLock<Arc<regex::Regex>> = OnceLock::new();
pub fn parse_playlist(playlist: &mut stream::Playlist) -> Res<Vec<stream::Stream>> {
    let mut streams = Vec::new();
    for line in (playlist.playlist.as_ref()).ok_or_else(o!())?.lines() {
        // parse MP4 header
        if playlist.mp4_header.is_none() {
            if line.contains("EXT-X-MAP:URI") {
                // parse header url
                let header_url_split = line.split("\"").collect::<Vec<&str>>();
                if header_url_split.len() < 2 {
                    return Err("can not get mp4 header file".into());
                }
                let header_url = format!(
                    "{}/{}",
                    util::url_prefix(&playlist.playlist_url, true).ok_or_else(o!())?,
                    header_url_split[1]
                );
                let http_headers = util::create_headers(serde_json::json!({
                    "user-agent": &playlist.settings.user_agent,
                }))
                .map_err(s!())?;
                let http_headers = add_platform_headers(http_headers).map_err(s!())?;
                let header =
                    util::get_retry_vec(&header_url, 5, Some(&http_headers)).map_err(s!())?;
                playlist.mp4_header = Some(sync::Arc::new(header))
            }
        }
        if line.len() == 0 || &line[..1] == "#" {
            continue;
        }
        // parse stream id
        let re = REGEX_PARSE.get_or_init(|| regex::Regex::new(r"-(\d*).llhls.mp4").unwrap().into());
        let id = re
            .captures(line)
            .and_then(|caps| caps.get(1)?.as_str().parse::<u32>().ok())
            .ok_or_else(o!())?;
        // parse filenames
        let date = util::date();
        let filename = format!("CS_{}_{}", playlist.username, date);
        streams.push(stream::Stream::new(
            &filename,
            line.into(),
            None,
            id,
            Platform::SODA,
            playlist.settings.user_agent.clone(),
            playlist.mp4_header.clone(),
            None,
        ));
    }
    Ok(streams)
}
