-- One row per person per question on a review page (/review/). A second vote replaces the first.
CREATE TABLE votes (
  poll    TEXT NOT NULL,              -- the question's id, from its ```poll block
  voter   TEXT NOT NULL,              -- $_user: who signed in, an id of this project's
  name    TEXT,                       -- $_name and $_picture, to show beside a comment
  picture TEXT,
  owner   INTEGER NOT NULL DEFAULT 0, -- 1 for the project's owner: their vote is the decision
  choice  TEXT NOT NULL,              -- the option's letter, or "other"
  comment TEXT NOT NULL DEFAULT '',
  at      TEXT NOT NULL DEFAULT (datetime('now')),
  PRIMARY KEY (poll, voter)
);
