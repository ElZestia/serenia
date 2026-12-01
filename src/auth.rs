//! Auth inheritance and applying auth to an outgoing request.

use crate::model::{ApiKeyIn, Auth};
use base64::Engine;

/// The auth a request uses. `ancestors` runs from the nearest folder up to the collection.
/// Never returns `Inherit`: an all-inherit chain means no auth.
pub fn effective_auth(own: &Auth, ancestors: &[(String, Auth)]) -> Auth {
    if !matches!(own, Auth::Inherit) {
        return own.clone();
    }
    ancestors
        .iter()
        .map(|(_, auth)| auth)
        .find(|auth| !matches!(auth, Auth::Inherit))
        .cloned()
        .unwrap_or(Auth::None)
}

/// Name of the folder or collection that the inherited auth comes from, if any.
pub fn auth_source(ancestors: &[(String, Auth)]) -> Option<&str> {
    ancestors.iter().find(|(_, auth)| !matches!(auth, Auth::Inherit)).map(|(name, _)| name.as_str())
}

/// Add auth to outgoing headers and query params. Bearer and Basic never add a second Authorization header.
pub fn apply_auth(auth: &Auth, headers: &mut Vec<(String, String)>, query: &mut Vec<(String, String)>) {
    let has_authorization = headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("authorization"));
    match auth {
        Auth::Inherit | Auth::None => {}
        Auth::Bearer { token } => {
            if !has_authorization {
                headers.push(("Authorization".into(), format!("Bearer {token}")));
            }
        }
        Auth::Basic { username, password } => {
            if !has_authorization {
                let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{username}:{password}"));
                headers.push(("Authorization".into(), format!("Basic {encoded}")));
            }
        }
        Auth::ApiKey { key, value, location } => match location {
            ApiKeyIn::Header => headers.push((key.clone(), value.clone())),
            ApiKeyIn::Query => query.push((key.clone(), value.clone())),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bearer(t: &str) -> Auth {
        Auth::Bearer { token: t.into() }
    }

    #[test]
    fn inherit_walks_up_and_all_inherit_means_none() {
        let chain = vec![
            ("Folder".to_string(), Auth::Inherit),
            ("API".to_string(), bearer("{{token}}")),
        ];
        assert_eq!(effective_auth(&Auth::Inherit, &chain), bearer("{{token}}"));
        assert_eq!(auth_source(&chain), Some("API"));

        let none = vec![("Folder".to_string(), Auth::Inherit), ("API".to_string(), Auth::Inherit)];
        assert_eq!(effective_auth(&Auth::Inherit, &none), Auth::None);
        assert_eq!(auth_source(&none), None);
    }

    #[test]
    fn nearest_folder_wins() {
        let chain = vec![
            ("Folder".to_string(), Auth::Basic { username: "u".into(), password: "p".into() }),
            ("API".to_string(), bearer("t")),
        ];
        assert_eq!(effective_auth(&Auth::Inherit, &chain), Auth::Basic { username: "u".into(), password: "p".into() });
    }

    #[test]
    fn bearer_and_basic_headers() {
        let (mut h, mut q) = (vec![], vec![]);
        apply_auth(&bearer("abc"), &mut h, &mut q);
        assert_eq!(h, [("Authorization".to_string(), "Bearer abc".to_string())]);

        let (mut h, mut q) = (vec![], vec![]);
        apply_auth(&Auth::Basic { username: "u".into(), password: "p".into() }, &mut h, &mut q);
        assert_eq!(h[0].1, "Basic dTpw");
    }

    #[test]
    fn api_key_in_header_and_query() {
        let (mut h, mut q) = (vec![], vec![]);
        apply_auth(&Auth::ApiKey { key: "X-K".into(), value: "v".into(), location: ApiKeyIn::Header }, &mut h, &mut q);
        assert_eq!(h, [("X-K".to_string(), "v".to_string())]);
        assert!(q.is_empty());

        let (mut h, mut q) = (vec![], vec![]);
        apply_auth(&Auth::ApiKey { key: "k".into(), value: "v".into(), location: ApiKeyIn::Query }, &mut h, &mut q);
        assert_eq!(q, [("k".to_string(), "v".to_string())]);
        assert!(h.is_empty());
    }

    #[test]
    fn existing_authorization_header_is_not_duplicated() {
        let mut h = vec![("authorization".to_string(), "Custom xyz".to_string())];
        let mut q = vec![];
        apply_auth(&bearer("abc"), &mut h, &mut q);
        assert_eq!(h, [("authorization".to_string(), "Custom xyz".to_string())]);
    }
}
