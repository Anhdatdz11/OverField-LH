CREATE TABLE player_login_days (
  player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
  day INTEGER NOT NULL,
  PRIMARY KEY(player_id,day)
);

CREATE TABLE player_bp_progress (
  player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
  pass_id INTEGER NOT NULL, activity_id INTEGER NOT NULL, achieve_id INTEGER NOT NULL,
  period_key INTEGER NOT NULL, count INTEGER NOT NULL CHECK(count >= 0),
  PRIMARY KEY(player_id,pass_id,activity_id,achieve_id,period_key)
);

CREATE TABLE player_progress_actions (
  player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
  request_key TEXT NOT NULL,
  PRIMARY KEY(player_id,request_key)
);

CREATE TABLE player_bp_quest_claims (
  player_id INTEGER NOT NULL REFERENCES players(player_id) ON DELETE CASCADE,
  pass_id INTEGER NOT NULL, activity_id INTEGER NOT NULL, achieve_id INTEGER NOT NULL,
  period_key INTEGER NOT NULL,
  PRIMARY KEY(player_id,pass_id,activity_id,achieve_id,period_key)
);
