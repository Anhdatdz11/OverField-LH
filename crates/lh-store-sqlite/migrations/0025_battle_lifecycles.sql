ALTER TABLE player_dungeons ADD COLUMN last_duration_ms INTEGER CHECK(last_duration_ms >= 0);
ALTER TABLE player_dungeons ADD COLUMN best_duration_ms INTEGER CHECK(best_duration_ms >= 0);
-- Previous timed clears stored the best duration in the epoch field.
-- Catalog durations cannot reach 10^9 ms; archive epochs are above 10^9 s.
UPDATE player_dungeons SET best_duration_ms=last_finish_time,last_finish_time=0
  WHERE finish_times>0 AND last_finish_time>0 AND last_finish_time<1000000000;
