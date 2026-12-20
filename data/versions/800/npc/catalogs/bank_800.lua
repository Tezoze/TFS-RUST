-- The bank account at the banker NPCs (7.9 bank system), for 8.0 and 8.60; the engine adds the
-- 8.40 junior accounts and the 8.60 capacity check (formulas.bank). Hand-written, not generated:
-- see docs/860/BANK_860.md. The custom actions are the shared ones of data/npc/lib/bank.lua.
-- Bankers append this catalog before "gen-bank" (the 7.72 coin change) so its "bank" answer wins.
-- The 2007 pages ("Bank" rev 121729, "Bank Account" rev 121721) quote the same deposit, withdraw,
-- transfer and balance lines as the 2010 ones.
-- "bank": Jessica/Transcripts rev 300840 (2010-06-01); there is no 2007 transcript.
return {
	{
		when = {
			{ words = { "bank" } },
		},
		actions = {
			{ say = "We can change money for you. You can also access your bank account." },
		},
	},
	{
		when = {
			{ words = { "balance" } },
		},
		actions = {
			{ custom = "bank_balance" },
		},
	},
	{
		when = {
			{ words = { "deposit" } },
		},
		actions = {
			{ custom = "bank_deposit" },
		},
	},
	{
		when = {
			{ words = { "withdraw" } },
		},
		actions = {
			{ custom = "bank_withdraw" },
		},
	},
	{
		when = {
			{ words = { "transfer" } },
		},
		actions = {
			{ custom = "bank_transfer" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1201 },
			{ words = { "yes" } },
		},
		actions = {
			{ custom = "bank_deposit_yes" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1202 },
			{ words = { "yes" } },
		},
		actions = {
			{ custom = "bank_withdraw_yes" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1203 },
			{ words = { "yes" } },
		},
		actions = {
			{ custom = "bank_transfer_yes" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1205 },
			{ capture = 1 },
		},
		actions = {
			{ custom = "bank_deposit" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1206 },
			{ capture = 1 },
		},
		actions = {
			{ custom = "bank_withdraw" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1207 },
			{ capture = 1 },
		},
		actions = {
			{ custom = "bank_transfer" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1204 },
		},
		actions = {
			{ custom = "bank_transfer_name" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1201 },
		},
		actions = {
			{ custom = "bank_cancel" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1202 },
		},
		actions = {
			{ custom = "bank_cancel" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1203 },
		},
		actions = {
			{ custom = "bank_cancel" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1205 },
		},
		actions = {
			{ custom = "bank_cancel" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1206 },
		},
		actions = {
			{ custom = "bank_cancel" },
		},
	},
	{
		when = {
			{ expr = { session = "topic" }, op = "=", rhs = 1207 },
		},
		actions = {
			{ custom = "bank_cancel" },
		},
	},
}
