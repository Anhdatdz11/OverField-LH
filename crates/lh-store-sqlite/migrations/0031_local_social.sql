CREATE TABLE social_links (
    player INTEGER NOT NULL REFERENCES players(player_id),
    other INTEGER NOT NULL REFERENCES players(player_id),
    kind INTEGER NOT NULL CHECK(kind BETWEEN 1 AND 3),
    PRIMARY KEY(player,other), CHECK(player<>other)
);
CREATE TABLE private_messages (
    id INTEGER PRIMARY KEY,
    sender INTEGER NOT NULL REFERENCES players(player_id),
    recipient INTEGER NOT NULL REFERENCES players(player_id),
    payload BLOB NOT NULL, request_key TEXT NOT NULL UNIQUE
);
CREATE INDEX private_pair ON private_messages(sender,recipient,id);
CREATE TABLE shared_photos (
    code INTEGER PRIMARY KEY AUTOINCREMENT,
    owner INTEGER NOT NULL REFERENCES players(player_id),
    created INTEGER NOT NULL, metadata BLOB NOT NULL, payload BLOB NOT NULL,
    request_key TEXT NOT NULL UNIQUE
);
CREATE TABLE photo_marks (
    code INTEGER NOT NULL REFERENCES shared_photos(code) ON DELETE CASCADE,
    player INTEGER NOT NULL REFERENCES players(player_id),
    kind INTEGER NOT NULL CHECK(kind IN (1,3)),
    created INTEGER NOT NULL,
    PRIMARY KEY(code,player,kind)
);
