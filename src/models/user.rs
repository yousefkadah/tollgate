use laravel::auth::{Authenticatable, RememberToken};
use laravel::crypt::Encrypted;
use laravel::db::Json;
use laravel::hash::PasswordHash;
use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::actions::microsoft;
use crate::config::sso::Sso;

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: u64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: Option<PasswordHash>,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    /// Set for people who sign in elsewhere: through the identity provider in the settings, or
    /// with their work account at Microsoft.
    #[serde(skip)]
    pub provider: Option<String>,
    #[serde(skip)]
    pub provider_id: Option<String>,
    #[serde(skip)]
    pub signed_in_at: Option<Timestamp>,
    /// What the person's authenticator app makes its codes from.
    #[serde(skip)]
    pub second_step_key: Option<Encrypted<String>>,
    /// Since when a code is asked for after the password. None until the app proved it
    /// makes the right ones.
    #[serde(skip)]
    pub second_step_at: Option<Timestamp>,
    /// The last moment whose code opened.
    #[serde(skip)]
    pub second_step_used: Option<i64>,
    /// The hashes of the codes they put away.
    #[serde(skip)]
    pub spare_codes: Option<Json<Vec<String>>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl User {
    /// Whether someone else says that they still belong here: the identity provider while that
    /// is on, or Microsoft. The latter holds even while it is turned off, so nobody who has no
    /// other way in stays in by that.
    pub fn vouched_for(&self) -> bool {
        self.by_microsoft() || (self.provider.is_some() && laravel::config().section::<Sso>().enabled())
    }

    pub fn by_microsoft(&self) -> bool {
        self.provider.as_deref() == Some(microsoft::PROVIDER)
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
        })
    }

    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }
}
