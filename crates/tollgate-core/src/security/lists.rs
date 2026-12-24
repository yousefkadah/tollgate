//! The lists themselves: what keeps each kind of feature safe, in words anyone can follow.
//!
//! A point is worth what it costs when it is missing, not how often it is. The keys are kept
//! with every check ever made, so one is never given to another point.

use crate::review::Severity::{self, Critical, High, Medium};

/// A point as it is written here: the end of its key, its weight, its title and what it means.
pub(super) type Written = (&'static str, Severity, &'static str, &'static str);

/// Each topic: its key, its name, what it is about and its points.
pub(super) const LISTS: &[(&str, &str, &str, &[Written])] = &[
    (
        "login",
        "Login and sign-up",
        "Passwords, signing in, reset links and sessions.",
        &[
            (
                "hash",
                Critical,
                "Store passwords as a slow hash",
                "Passwords are kept only as a slow, salted hash made for passwords, such as Argon2id or bcrypt, through the framework's own function. They never reach a log, an error message, an email or an answer.",
            ),
            (
                "tries",
                High,
                "Limit wrong tries",
                "The forms for signing in, resetting a password and typing a code stop answering after a few wrong tries. The server counts them, per account and per address.",
            ),
            (
                "same_answer",
                Medium,
                "Never say whether an account exists",
                "Signing in, signing up and asking for a reset answer the same whether or not there is an account, so nobody can find out who has one.",
            ),
            (
                "reset",
                High,
                "Make reset links end",
                "A reset or sign-in link holds a long random value, works once, ends within an hour, and is stored only as a hash. A new password ends the account's other sessions.",
            ),
            (
                "sessions",
                High,
                "Protect sessions",
                "The session gets a new ID at sign-in and ends on the server at sign-out. Its cookie is HttpOnly, Secure and SameSite, and no session token is kept where a page's scripts can read it.",
            ),
            (
                "second_step",
                Medium,
                "Offer a second step",
                "People can turn on a second step, such as a passkey or a code from an app. A code works once, ends quickly and allows few tries.",
            ),
            (
                "change",
                High,
                "Ask again before the email or password changes",
                "Changing the email address, the password or the second step asks for the current password first, and tells the old address about it.",
            ),
            (
                "redirects",
                Medium,
                "Send people only to your own pages",
                "Where to go after signing in is checked on the server: a page of this app, never another site.",
            ),
        ],
    ),
    (
        "admin",
        "Super admin and roles",
        "Who may do what, and what an admin can do to others.",
        &[
            (
                "server",
                Critical,
                "Check the role on the server every time",
                "Every admin page and action checks the person's role on the server. Hiding a button is no check, and where no check says yes, the answer is no.",
            ),
            (
                "raise",
                Critical,
                "Let nobody raise their own role",
                "A role is given only by someone who may give it, never above their own, and never through a field someone can add to a form or a call, such as is_admin.",
            ),
            (
                "second_step",
                High,
                "Require a second step for admins",
                "Nobody reaches the admin pages without a second step, such as a passkey or a code from an app.",
            ),
            (
                "log",
                High,
                "Log what admins do",
                "What an admin changes or looks up is logged with who, what and when, in a place admins can't edit or empty.",
            ),
            (
                "acting_as",
                High,
                "Limit acting as a customer",
                "Where an admin can sign in as a customer, every page shows it, the log names the admin, and the password and payments stay out of reach.",
            ),
            (
                "default",
                High,
                "Ship no ready-made admin",
                "No admin account or password is in the code, in data that reaches production or in the documentation. Whoever installs the app makes the first admin.",
            ),
            (
                "dangerous",
                Medium,
                "Ask again before what can't be undone",
                "Deleting accounts, exporting everyone's data and changing roles ask for the password again, or for a second admin.",
            ),
        ],
    ),
    (
        "customer_data",
        "Customer data",
        "One customer never sees what belongs to another.",
        &[
            (
                "owner",
                Critical,
                "Check who owns a record, every time",
                "Each read and each change checks on the server that the record belongs to the signed-in person or their company. An ID from an address or a form proves nothing.",
            ),
            (
                "lists",
                High,
                "Keep lists, searches and exports to their owner",
                "Lists, searches, totals and exports are narrowed to the signed-in person or company in the query itself, and so is everything loaded with them.",
            ),
            (
                "files",
                High,
                "Guard files like the records they belong to",
                "Documents, pictures and exports are checked like their record. A link to one ends, and can't be guessed.",
            ),
            (
                "behind",
                Medium,
                "Keep customers apart behind the scenes",
                "Jobs, caches, events and notifications carry whose data they hold, so one customer's never turns up for another.",
            ),
            (
                "little",
                Medium,
                "Send only what a page needs",
                "Answers, logs and error reports leave out what isn't shown, such as password hashes, tokens and other people's details.",
            ),
        ],
    ),
    (
        "marketing",
        "Marketing messages",
        "Campaigns that can't be used for phishing or spam.",
        &[
            (
                "senders",
                High,
                "Send only from proven senders",
                "A campaign goes out only from an address, a domain or a number the account has proved is its own, and the sender's name can't pretend to be someone else.",
            ),
            (
                "links",
                High,
                "Check the links in messages",
                "Links are checked against a list of dangerous sites. One whose text names another site than it leads to is refused, and whoever reviews a message sees where each one goes.",
            ),
            (
                "limits",
                High,
                "Start new accounts with low limits",
                "A new account can send only a little a day. The server keeps the limit, and it grows with time and good behaviour.",
            ),
            (
                "first_big",
                Medium,
                "Have a person look at the first big campaign",
                "A first campaign, or one far bigger than usual, waits until someone on your side has read it.",
            ),
            (
                "consent",
                High,
                "Send only to people who agreed",
                "Each contact has when and how they agreed. A list without that can't be sent to.",
            ),
            (
                "unsubscribe",
                High,
                "Let people stop messages in one click",
                "Every message has a way out that needs no sign-in, works at once and holds for every later campaign.",
            ),
            (
                "abuse",
                High,
                "Be able to stop an abuser at once",
                "Whoever gets a message can report it, and an admin can stop an account's sending, also what already waits to go out.",
            ),
            (
                "secrets",
                High,
                "Let no message ask for passwords or cards",
                "Templates and landing pages can't have a field for a password, a sign-in code or a card, and can't look like another company's sign-in page.",
            ),
        ],
    ),
    (
        "payments",
        "Payments",
        "Cards, prices, refunds and what the provider tells you.",
        &[
            (
                "cards",
                Critical,
                "Keep card numbers off your server",
                "Cards are typed into the payment provider's own page or field. This app never receives, stores or logs a card number or its security code.",
            ),
            (
                "price",
                Critical,
                "Work out the price on the server",
                "The amount, the discount and the currency come from the server's own data, never from what the browser sent.",
            ),
            (
                "messages",
                High,
                "Check that payment messages are real",
                "A message that something was paid counts only with the provider's valid signature, and once the amount is what the order asked for.",
            ),
            (
                "once",
                High,
                "Never charge or credit twice",
                "A second click, a repeated request or a repeated message changes nothing, because each payment has a key that is stored once.",
            ),
            (
                "refunds",
                High,
                "Limit who can refund",
                "Refunds, credits and price changes need a role, have a limit, and are logged with who made them.",
            ),
        ],
    ),
    (
        "uploads",
        "File uploads",
        "What people send you, and who can open it.",
        &[
            (
                "type",
                High,
                "Accept only the files you need",
                "The server checks the size and the type, by the file's content and not its name, against a short list of what is allowed.",
            ),
            (
                "run",
                Critical,
                "Never let an uploaded file run",
                "Uploads are kept outside every folder the server runs code from, and nothing runs, includes or unpacks them blindly.",
            ),
            (
                "serve",
                High,
                "Serve uploads so a browser won't run them",
                "Uploads come from another domain or as downloads, with a fixed type and nosniff. HTML and SVG never open as a page of this app.",
            ),
            (
                "who",
                High,
                "Check who may open a file",
                "Each download checks that this person may have the file. The address of a file is no secret.",
            ),
            (
                "names",
                High,
                "Never build a path from a file's name",
                "The server makes up the stored name. The name a person gave is only shown, so ../ in it leads nowhere.",
            ),
        ],
    ),
    (
        "api",
        "API keys and webhooks",
        "Keys, messages from other systems and addresses you call.",
        &[
            (
                "code",
                Critical,
                "Keep keys out of the code and the browser",
                "Keys come from the environment or a store for secrets. None is in the code, a page, an app or a log.",
            ),
            (
                "stored",
                High,
                "Show a key once and store its hash",
                "A key you hand out is a long random value, shown once and stored only as a hash.",
            ),
            (
                "narrow",
                Medium,
                "Make keys narrow and easy to cancel",
                "A key belongs to someone, allows only what it is for, ends, and can be cancelled at once.",
            ),
            (
                "webhooks",
                High,
                "Check who sent a webhook",
                "An incoming message counts only with a valid signature, compared in constant time, and an old one can't be sent again.",
            ),
            (
                "addresses",
                High,
                "Check an address before you call it",
                "An address someone typed is called only once its host is checked, also after a redirect: never this machine, the private network or a cloud's metadata.",
            ),
            (
                "limits",
                Medium,
                "Limit how often it can be called",
                "Each key and each address has a limit, and a list has a largest page.",
            ),
        ],
    ),
    (
        "forms",
        "Forms and input",
        "Whatever people can type or send.",
        &[
            (
                "server",
                High,
                "Check every field on the server",
                "The server checks the type, the length and the allowed values of each field. A check in the browser is only a comfort.",
            ),
            (
                "queries",
                Critical,
                "Never build a query or command from input",
                "Values reach the database as parameters and a program as separate arguments. None is joined into SQL, a shell command, a template or code.",
            ),
            (
                "text",
                High,
                "Show input as text",
                "What people typed is escaped wherever it is shown. Where rich text is allowed, a known library cleans it on the server.",
            ),
            (
                "other_sites",
                High,
                "Refuse forms sent from other sites",
                "Each request that changes something carries this app's CSRF token or a SameSite cookie, and a plain link never changes anything.",
            ),
            (
                "fields",
                High,
                "Take only the fields the form has",
                "The server copies a named list of fields. An extra one, such as a role, an owner or a price, is ignored.",
            ),
            (
                "errors",
                Medium,
                "Keep the inside out of error messages",
                "People see a short message. Stack traces, queries and file paths go only to the log, without passwords or tokens.",
            ),
        ],
    ),
];
