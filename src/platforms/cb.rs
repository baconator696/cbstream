use {
    crate::{config::Settings, debug_eprintln, e, o, platforms::Platform, s, stream, util},
    std::{
        collections::{BTreeMap, HashMap},
        sync::{Arc, OnceLock},
        *,
    },
};
type Res<T> = Result<T, Box<dyn error::Error>>;

pub fn add_platform_headers(mut headers: HashMap<String, String>) -> Res<HashMap<String, String>> {
    let platform_headers = util::create_headers(serde_json::json!({
        "referer": "https://chaturbate.com",
        "accept-language": "en-US,en;q=0.9",
        "cache-control": "no-cache",
        "origin": "https://chaturbate.com",
        "pragma": "no-cache",
        "priority": "u=1, i",
    }))
    .map_err(s!())?;
    headers.extend(platform_headers);
    Ok(headers)
}

static REGEX_AUDIO_MATCH: OnceLock<Arc<regex::Regex>> = OnceLock::new();

pub fn get_playlist(
    username: &str,
    settings: Arc<Settings>,
) -> Res<(Option<String>, Option<String>)> {
    let username = username.to_lowercase();
    let headers = util::create_headers(serde_json::json!({
        "user-agent": &settings.user_agent,

    }))
    .map_err(s!())?;
    let headers = add_platform_headers(headers).map_err(s!())?;
    // get model playlist link
    let url = format!("https://chaturbate.com/api/chatvideocontext/{}/", username);
    let mut json_raw = match util::get_retry(&url, 1, Some(&headers)) {
        Ok(r) => Ok::<String, Box<dyn error::Error>>(r),
        Err(e) => {
            if e.to_string().contains("Unauthorized") {
                debug_eprintln!("{}", e);
                return Ok((None, None));
            }
            if e.to_string().contains("404 Not Found") {
                eprintln!("CB user {} not found", username);
            }
            Err(e)
        }
    }
    .map_err(s!())?;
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
    let playlist_url = json
        .get("hls_source")
        .and_then(|v| v.as_str())
        .ok_or_else(o!())?;
    if playlist_url.len() == 0 {
        return Ok((None, None));
    }
    // get playlist of resolutions
    let playlist = util::get_retry(&playlist_url, 1, Some(&headers)).map_err(s!())?;
    let playlist_audio_url = if playlist.contains("audio") {
        let re: &Arc<regex::Regex> = REGEX_AUDIO_MATCH.get_or_init(|| {
            regex::Regex::new(r#"audio_aac_.*?URI="([^"]+)""#)
                .unwrap()
                .into()
        });
        if let Some(audio_uri) = re
            .captures(&playlist)
            .and_then(|c| Some(c.get(1)?.as_str()))
        {
            let prefix = util::url_prefix(playlist_url, false).ok_or_else(o!())?;
            Some(format!("{}{}", prefix, audio_uri))
        } else {
            None
        }
    } else {
        None
    };
    for line in playlist.lines().rev() {
        if line.len() < 5 || &line[..1] == "#" {
            continue;
        }
        let space = if playlist_audio_url.is_some() {
            ""
        } else {
            "/"
        };
        let playlist_url = Some(format!(
            "{}{}{}",
            util::url_prefix(playlist_url, false).ok_or_else(o!())?,
            space,
            line
        ));
        return Ok((playlist_url, playlist_audio_url));
    }
    Ok((None, None))
}
// parse legacy playlist
pub fn parse_playlist(playlist: &mut stream::Playlist) -> Res<Vec<stream::Stream>> {
    //if playlist.playlist_audio_url.is_some() {
    return combine_playlist_audio_video(playlist);
    //}
    //// legacy ts streams, disabling before removal
    //let mut streams = Vec::new();
    //for line in (playlist.playlist.as_ref()).ok_or_else(o!())?.lines() {
    //    if line.len() == 0 || &line[..1] == "#" {
    //        continue;
    //    }
    //    let full_url = format!(
    //        "{}/{}",
    //        util::url_prefix(&playlist.playlist_url, false).ok_or_else(o!())?,
    //        line
    //    );
    //    // parse stream id
    //    let id = line.split("_").last().ok_or_else(o!())?;
    //    let n = id.find(".").ok_or_else(o!())?;
    //    let id = (&id[..n]).trim().parse::<u32>().map_err(e!())?;
    //    // parse filenames
    //    let date = util::date();
    //    let filename = format!("CB_{}_{}", playlist.username, date);
    //    streams.push(stream::Stream::new(
    //        &filename,
    //        &full_url,
    //        None,
    //        id,
    //        Platform::CB,
    //        playlist.settings.user_agent.clone(),
    //        None,
    //        None,
    //    ));
    //}
    //
    //Ok(streams)
}
fn combine_playlist_audio_video(playlist: &mut stream::Playlist) -> Res<Vec<stream::Stream>> {
    let mut streams = Vec::new();
    let video_streams = parse_playlist_audio_video(playlist, false).map_err(s!())?;
    let audio_streams = parse_playlist_audio_video(playlist, true).map_err(s!())?;
    for (id, info) in video_streams {
        let key = id + 1;
        if audio_streams.contains_key(&key) {
            let filename = info.filename.as_str();
            let video_url = info.url.as_str();
            let audio_url = Some(audio_streams[&key].url.as_str());
            let new_stream = stream::Stream::new(
                filename,
                video_url,
                audio_url,
                id,
                Platform::CB,
                playlist.settings.user_agent.clone(),
                playlist.mp4_header.clone(),
                playlist.mp4_header_audio.clone(),
            );
            streams.push(new_stream);
        }
    }
    Ok(streams)
}
struct Info {
    url: String,
    filename: String,
}
fn parse_playlist_audio_video(
    playlist: &mut stream::Playlist,
    audio: bool,
) -> Res<BTreeMap<u32, Info>> {
    let mut streams: BTreeMap<u32, Info> = BTreeMap::new();
    let playlist_text = if audio {
        playlist.playlist_audio.as_ref().ok_or_else(o!())?
    } else {
        playlist.playlist.as_ref().ok_or_else(o!())?
    };
    let playlist_mp4_header = if audio {
        &mut playlist.mp4_header_audio
    } else {
        &mut playlist.mp4_header
    };
    let playlist_url: &str = if audio {
        playlist.playlist_audio_url.as_ref().ok_or_else(o!())?
    } else {
        playlist.playlist_url.as_ref()
    };
    for line in playlist_text.lines() {
        // parse MP4 header
        if playlist_mp4_header.is_none() {
            if line.contains("EXT-X-MAP:URI") {
                // parse header url
                let header_url_split = line.split("\"").collect::<Vec<&str>>();
                if header_url_split.len() < 2 {
                    return Err("can not get mp4 header file".into());
                }
                let header_url = format!(
                    "{}{}",
                    util::url_prefix(playlist_url, false).ok_or_else(o!())?,
                    header_url_split[1]
                );
                let http_headers = util::create_headers(serde_json::json!({
                    "user-agent": &playlist.settings.user_agent,
                }))
                .map_err(s!())?;
                let http_headers = add_platform_headers(http_headers).map_err(s!())?;
                let header =
                    util::get_retry_vec(&header_url, 5, Some(&http_headers)).map_err(s!())?;
                *playlist_mp4_header = Some(sync::Arc::new(header))
            }
        }
        if line.len() == 0 || &line[..1] == "#" {
            continue;
        }
        let full_url = format!(
            "{}{}",
            util::url_prefix(&playlist.playlist_url, false).ok_or_else(o!())?,
            line
        );
        // parse stream id
        let id = line
            .split("/")
            .last()
            .ok_or_else(o!())?
            .split("_")
            .collect::<Vec<_>>();
        let id2 = id.get(2).ok_or_else(o!())?;
        let id = id2.trim().parse::<u32>().map_err(e!())?;
        // parse filenames
        let date = util::date();
        let filename = format!("CB_{}_{}", playlist.username, date);
        let stream = Info {
            url: full_url,
            filename,
        };
        streams.insert(id, stream);
    }
    Ok(streams)
}
