use {
    crate::{config::Settings, debug_eprintln, e, o, platforms::Platform, s, stream, util},
    std::{collections::HashMap, sync::Arc, *},
};
type Res<T> = Result<T, Box<dyn error::Error>>;

pub fn add_platform_headers(mut headers: HashMap<String, String>) -> Res<HashMap<String, String>> {
    let platform_headers = util::create_headers(serde_json::json!({
        "referer": "https://www.cam4.com/",
    }))
    .map_err(s!())?;
    headers.extend(platform_headers);
    Ok(headers)
}

pub fn get_playlist(
    username: &str,
    settings: Arc<Settings>,
) -> Res<(Option<String>, Option<String>)> {
    let headers = util::create_headers(serde_json::json!({
        "user-agent": &settings.user_agent,
    }))
    .map_err(s!())?;
    let headers = add_platform_headers(headers).map_err(s!())?;
    let ret = match main_playlist(username, Some(&headers)).map_err(s!()) {
        Ok(r) => r,
        Err(e) => {
            debug_eprintln!("{}", e);
            alt_playlist(username, Some(&headers)).map_err(s!())?
        }
    };
    return Ok(ret);
}
fn main_playlist(
    username: &str,
    headers: Option<&HashMap<String, String>>,
) -> Res<(Option<String>, Option<String>)> {
    let url = format!(
        "https://www.cam4.com/rest/v1.0/profile/{}/streamInfo",
        username
    );
    let mut json_raw = util::get_retry(&url, 1, headers).map_err(s!())?;
    let json: serde_json::Value = match serde_json::from_str(&json_raw).map_err(e!()) {
        Ok(r) => r,
        Err(e) => {
            if !env::var("DEBUG").is_ok() {
                json_raw.truncate(100);
            }
            let err = format!("{}: {}", e, json_raw);
            return Err(err)?;
        }
    };
    let main_playlist_url = json
        .get("cdnURL")
        .and_then(|v| v.as_str())
        .ok_or_else(o!())?;
    let main_playlist = util::get_retry(main_playlist_url, 1, headers).map_err(s!())?;
    for line in main_playlist.lines() {
        if line.len() < 5 || &line[..1] == "#" {
            continue;
        }
        let playlist_link = format!(
            "{}/{}",
            util::url_prefix(&main_playlist_url, true).ok_or_else(o!())?,
            line
        );
        return Ok((Some(playlist_link), None));
    }
    return Ok((None, None));
}
fn alt_playlist(
    username: &str,
    headers: Option<&HashMap<String, String>>,
) -> Res<(Option<String>, Option<String>)> {
    let url = format!(
        "https://api.cam4.com/webchat/requestAccess?roomname={}&chat_history_limit=0",
        username
    );
    let mut json_raw = util::get_retry(&url, 1, headers).map_err(s!())?;
    let json: serde_json::Value = match serde_json::from_str(&json_raw).map_err(e!()) {
        Ok(r) => r,
        Err(e) => {
            if !env::var("DEBUG").is_ok() {
                json_raw.truncate(100);
            }
            let err = format!("{}: {}", e, json_raw);
            return Err(err)?;
        }
    };
    let main_playlist_url = match json
        .get("output")
        .and_then(|v1| {
            v1.as_array()?
                .iter()
                .find_map(|v2| (v2.get("protocol")?.as_str()? == "HLS").then_some(v2))?
                .get("uri")?
                .as_str()
        })
        .ok_or_else(o!())
    {
        Ok(r) => r,
        Err(e) => {
            debug_eprintln!("{}", e);
            return Ok((None, None));
        }
    };
    let main_playlist = util::get_retry(main_playlist_url, 1, headers).map_err(s!())?;
    for line in main_playlist.lines() {
        if line.len() < 5 || &line[..1] == "#" {
            continue;
        }
        let playlist_link = format!(
            "{}/{}",
            util::url_prefix(&main_playlist_url, true).ok_or_else(o!())?,
            line
        );
        return Ok((Some(playlist_link), None));
    }
    return Ok((None, None));
}

pub fn parse_playlist(playlist: &mut stream::Playlist) -> Res<Vec<stream::Stream>> {
    let mut streams = Vec::new();
    for line in playlist.playlist.as_ref().ok_or_else(o!())?.lines() {
        if line.len() == 0 || &line[..1] == "#" {
            continue;
        }
        // parse relevant information
        // parse stream id
        let id = line
            .find(".ts")
            .and_then(|n| line.get(..n)?.split("_").last()?.parse::<u64>().ok())
            .ok_or_else(o!())?;
        let id = if playlist.playlist.as_ref().unwrap().contains("SERVER") {
            id as u32
        } else {
            (id / 1000) as u32
        };
        //parse filenames
        let date = util::date();
        let filename = format!("C4_{}_{}", playlist.username, date);
        let url = format!(
            "{}/{}",
            util::url_prefix(&playlist.playlist_url, true).ok_or_else(o!())?,
            line
        );
        streams.push(stream::Stream::new(
            &filename,
            &url,
            None,
            id,
            Platform::F4F,
            playlist.settings.user_agent.clone(),
            None,
            None,
        ));
    }
    Ok(streams)
}
