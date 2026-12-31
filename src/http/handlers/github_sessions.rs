use laravel::auth::Auth;
use laravel::prelude::*;

use crate::actions::doors;
use crate::actions::github_sign_in::{self, Answer};
use crate::http::handlers::door_sessions;
use crate::models::{Door, User};

/// Finishes the sign-in this browser began, where GitHub sends it back to.
pub async fn show(auth: Auth<User>, session: Session, Query(answer): Query<Answer>) -> laravel::Result<Redirect> {
    let Some(attempt) = doors::attempt(&session, Door::Github) else {
        return door_sessions::nothing_under_way();
    };
    let app = doors::app_of(&attempt).await?;
    let came = match &app {
        Some(app) => github_sign_in::accept(app, &attempt, &answer, auth.user().await?.as_ref()).await?,
        None => Err("The app at GitHub changed meanwhile. Start again.".to_string()),
    };
    door_sessions::finish(&auth, &session, &attempt, app, came).await
}
