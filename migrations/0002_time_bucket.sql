-- Start of the hour, day, week, month or year that contains `at`, as local time in `tz`.
-- NULL for 'all', which puts every row in one group.
--
-- Weeks start on Sunday and are cut at New Year, so a week that spans two years gives two buckets.
-- This matches grouping by MongoDB's $year and $week.
CREATE FUNCTION time_bucket(at timestamptz, tz text, split text) RETURNS timestamp
LANGUAGE sql STABLE PARALLEL SAFE
RETURN CASE split
    WHEN 'all' THEN NULL
    WHEN 'week' THEN greatest(
        date_trunc('week', at AT TIME ZONE tz + interval '1 day') - interval '1 day',
        date_trunc('year', at AT TIME ZONE tz)
    )
    ELSE date_trunc(split, at AT TIME ZONE tz)
END;
