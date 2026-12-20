-- Bank accounts at banker NPCs (7.9): balance, deposit, withdraw and transfer.
--
-- Generic: any NPC's rules can name these as `custom` actions without registering them
-- (`NpcSharedAction`). The rules that use them are the catalog
-- `data/versions/800/npc/catalogs/bank_800.lua`; see docs/860/BANK_860.md.
--
-- The engine applies the rules of the shard (`formulas.bank`): the 8.40 limit of junior
-- accounts (characters without a vocation) and the 8.60 capacity check on withdrawals.
-- A script outside a dialogue can call the player methods directly:
--   player:bankDeposit(amount), player:bankWithdraw(amount),
--   player:bankTransfer(name, amount[, npc, doneText, failedText]),
--   player:bankChange(fromCoinId, toCoinId, count), player:getBankBalance()
-- Each returns "ok", "pending" (transfer to an offline character, finished later), "zero",
-- "money", "balance", "limit", "capacity", "self", "junior" or "target".

NpcBank = {}

-- Topics of the bank conversation (kept clear of the 7.72 catalog topics).
NpcBank.TOPIC_DEPOSIT = 1201
NpcBank.TOPIC_WITHDRAW = 1202
NpcBank.TOPIC_TRANSFER = 1203
NpcBank.TOPIC_TRANSFER_NAME = 1204
NpcBank.TOPIC_DEPOSIT_AMOUNT = 1205
NpcBank.TOPIC_WITHDRAW_AMOUNT = 1206
NpcBank.TOPIC_TRANSFER_AMOUNT = 1207

-- What the banker says. "wiki" lines are quoted by TibiaWiki "Bank Account" rev 211905
-- (2008-12-31); the others have no 2010 source and follow the later CipSoft bankers.
NpcBank.texts = {
	balance = "Your account balance is %d gold.", -- wiki
	balance100k = "You certainly have made a pretty penny. Your account balance is %d gold.", -- wiki
	balance1kk = "Wow, you've reached the magic number of one million gp! Your account balance is %d gold.", -- wiki
	balance10kk = "I think you must be one of the richest inhabitants of Tibia! Your account balance is %d gold.", -- wiki
	balanceJunior = "You have certainly made a pretty penny. Your account balance is %d gold. That also means that the limit of your junior bank account is exceeded - to deposit more money, you have to go to mainland.", -- wiki (Paulie)
	depositAsk = "Please tell me how much gold it is you would like to deposit.",
	depositZero = "You are joking, aren't you?", -- wiki
	depositConfirm = "Would you really like to deposit %d gold?", -- wiki
	depositDone = "Alright, we have added the amount of %d gold to your balance. You can withdraw your gold anytime you want to.", -- wiki
	depositNoMoney = "You do not have enough gold.",
	depositLimit = "Sorry, but a junior bank account cannot hold more than %d gold. To deposit more money, you have to go to mainland.",
	withdrawAsk = "Please tell me how much gold you would like to withdraw.",
	withdrawZero = "Sure, you want nothing you get nothing!", -- wiki
	withdrawConfirm = "Are you sure you wish to withdraw %d gold from your bank account?", -- wiki
	withdrawDone = "Here you are, %d gold. Please let me know if there is something else I can do for you.", -- wiki
	withdrawNoBalance = "There is not enough gold on your account.",
	withdrawCapacity = "Whoah, hold on, you have no room in your inventory to carry all those coins. I don't want you to drop it on the floor, maybe come back with a cart!",
	transferAsk = "Please tell me the amount of gold you would like to transfer.",
	transferZero = "Please think about it. Okay?", -- wiki
	transferName = "Who would you like transfer %d gold to?",
	transferConfirm = "Would you really like to transfer %d gold to %s?", -- wiki
	transferDone = "Very well. You have transferred %d gold to %s.", -- wiki
	transferMissing = "This player does not exist.",
	transferSelf = "You cannot transfer money to yourself.",
	transferJunior = "Sorry, but a junior bank account cannot transfer money.",
	transferTarget = "I'm afraid this character only holds a junior account at our bank. Do not worry, though. Once he has chosen his vocation, his account will be upgraded.",
	cancel = "As you wish. Is there something else I can do for you?",
}

local t = NpcBank.texts

local function say(npc, text, ...)
	npc:say(string.format(text, ...))
end

-- The first number in the message; nil when there is none. Not capped like `%1` (500).
function NpcBank.amountIn(message)
	local digits = string.match(message or "", "(%d+)")
	if not digits then
		return nil
	end
	return math.min(tonumber(digits), 2147483647)
end

-- "transfer 500 to Bob" -> "Bob"; nil without a "to".
function NpcBank.nameIn(message)
	local name = string.match(message or "", "%f[%a][Tt][Oo]%s+(.-)%s*$")
	if name == nil or name == "" then
		return nil
	end
	return name
end

local function isJunior(player)
	local vocation = player:getVocation()
	return vocation == nil or vocation:getId() == 0
end

function NpcBank.balanceText(player)
	local balance = player:getBankBalance()
	if isJunior(player) and balance >= 1000 then
		return string.format(t.balanceJunior, balance)
	elseif balance >= 10000000 then
		return string.format(t.balance10kk, balance)
	elseif balance >= 1000000 then
		return string.format(t.balance1kk, balance)
	elseif balance >= 100000 then
		return string.format(t.balance100k, balance)
	end
	return string.format(t.balance, balance)
end

NpcSharedAction("bank_balance", function(npc, player, vars)
	npc:say(NpcBank.balanceText(player))
	vars.topic = 0
end)

NpcSharedAction("bank_deposit", function(npc, player, vars)
	local amount
	if string.find(string.lower(vars.message or ""), "%f[%a]all%f[%A]") then
		amount = player:getMoney()
	else
		amount = NpcBank.amountIn(vars.message)
	end
	if amount == nil then
		npc:say(t.depositAsk)
		vars.topic = NpcBank.TOPIC_DEPOSIT_AMOUNT
	elseif amount == 0 then
		npc:say(t.depositZero)
		vars.topic = 0
	elseif player:getMoney() < amount then
		npc:say(t.depositNoMoney)
		vars.topic = 0
	else
		vars.amount = amount
		say(npc, t.depositConfirm, amount)
		vars.topic = NpcBank.TOPIC_DEPOSIT
	end
end)

NpcSharedAction("bank_deposit_yes", function(npc, player, vars)
	local amount = vars.amount
	local code = player:bankDeposit(amount)
	if code == "ok" then
		say(npc, t.depositDone, amount)
	elseif code == "limit" then
		say(npc, t.depositLimit, 1000)
	else
		npc:say(t.depositNoMoney)
	end
	vars.topic = 0
end)

NpcSharedAction("bank_withdraw", function(npc, player, vars)
	local amount = NpcBank.amountIn(vars.message)
	if amount == nil then
		npc:say(t.withdrawAsk)
		vars.topic = NpcBank.TOPIC_WITHDRAW_AMOUNT
	elseif amount == 0 then
		npc:say(t.withdrawZero)
		vars.topic = 0
	elseif player:getBankBalance() < amount then
		npc:say(t.withdrawNoBalance)
		vars.topic = 0
	else
		vars.amount = amount
		say(npc, t.withdrawConfirm, amount)
		vars.topic = NpcBank.TOPIC_WITHDRAW
	end
end)

NpcSharedAction("bank_withdraw_yes", function(npc, player, vars)
	local amount = vars.amount
	local code = player:bankWithdraw(amount)
	if code == "ok" then
		say(npc, t.withdrawDone, amount)
	elseif code == "capacity" then
		npc:say(t.withdrawCapacity)
	else
		npc:say(t.withdrawNoBalance)
	end
	vars.topic = 0
end)

local function confirmTransfer(npc, vars, amount, name)
	vars.amount = amount
	vars.text = name
	say(npc, t.transferConfirm, amount, name)
	vars.topic = NpcBank.TOPIC_TRANSFER
end

NpcSharedAction("bank_transfer", function(npc, player, vars)
	local amount = NpcBank.amountIn(vars.message)
	if amount == nil then
		npc:say(t.transferAsk)
		vars.topic = NpcBank.TOPIC_TRANSFER_AMOUNT
		return
	end
	if amount == 0 then
		npc:say(t.transferZero)
		vars.topic = 0
		return
	end
	if player:getBankBalance() < amount then
		npc:say(t.withdrawNoBalance)
		vars.topic = 0
		return
	end
	local name = NpcBank.nameIn(vars.message)
	if name == nil then
		vars.amount = amount
		say(npc, t.transferName, amount)
		vars.topic = NpcBank.TOPIC_TRANSFER_NAME
		return
	end
	confirmTransfer(npc, vars, amount, name)
end)

NpcSharedAction("bank_transfer_name", function(npc, player, vars)
	local name = string.match(vars.message or "", "^%s*(.-)%s*$")
	if name == "" then
		npc:say(t.transferMissing)
		vars.topic = 0
		return
	end
	confirmTransfer(npc, vars, vars.amount, name)
end)

NpcSharedAction("bank_transfer_yes", function(npc, player, vars)
	local amount, name = vars.amount, vars.text
	local done = string.format(t.transferDone, amount, name)
	local code = player:bankTransfer(name, amount, npc, done, t.transferMissing, t.transferTarget)
	if code == "ok" then
		npc:say(done)
	elseif code == "pending" then
		-- The banker answers once the character is found (or not).
	elseif code == "self" then
		npc:say(t.transferSelf)
	elseif code == "junior" then
		npc:say(t.transferJunior)
	elseif code == "target" then
		npc:say(t.transferTarget)
	elseif code == "zero" then
		npc:say(t.transferZero)
	else
		npc:say(t.withdrawNoBalance)
	end
	vars.topic = 0
	vars.text = ""
end)

NpcSharedAction("bank_cancel", function(npc, player, vars)
	npc:say(t.cancel)
	vars.topic = 0
	vars.text = ""
end)
