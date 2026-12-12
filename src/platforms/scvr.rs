use {
    crate::{
        config::Settings,
        platforms::sc,
        s,
        stream::{Playlist, Stream},
        util,
    },
    std::{collections::HashMap, sync::Arc, *},
};
type Res<T> = Result<T, Box<dyn error::Error>>;

pub fn add_platform_headers(mut headers: HashMap<String, String>) -> Res<HashMap<String, String>> {
    let platform_headers = util::create_headers(serde_json::json!({
        "referer": "https://vr.stripchat.com/",
    }))
    .map_err(s!())?;
    headers.extend(platform_headers);
    Ok(headers)
}

#[inline]
pub fn get_playlist(
    username: &str,
    settings: Arc<Settings>,
) -> Res<(Option<String>, Option<String>)> {
    sc::sc_get_playlist(username, true, settings)
}
#[inline]
pub fn parse_playlist(playlist: &mut Playlist) -> Res<Vec<Stream>> {
    sc::sc_parse_playlist(playlist, true)
}
