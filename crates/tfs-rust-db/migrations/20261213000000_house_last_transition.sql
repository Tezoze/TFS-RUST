-- 772 THouse::LastTransition (`houses.cc`): unix time the house last went to a new owner
-- (a paid auction or a transfer). A guest or subowner whose last logout is older is moved
-- out at login (`crplayer.cc` `IsInvited(..., LastLogoutTime)`). 0 means no recorded
-- transition, so existing rows move nobody.
ALTER TABLE `houses`
  ADD COLUMN `last_transition` int unsigned NOT NULL DEFAULT '0' AFTER `beds`;
