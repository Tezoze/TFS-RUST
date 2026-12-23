-- Quest chests by action id: 1000 + the quest number, which is also the storage key. These are
-- not item ids. `crates/tfs-rust-lua/tests/quest_chests.rs` checks them against both maps.
local chests = {
	[1014] = {
		storageValue = 14,
		item = {id = 2970, keynumber = 3800}, -- a copper key
	},
	[1015] = {
		storageValue = 15,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3598, count = 20}, -- a cookie
			{id = 2970, keynumber = 3801}, -- a copper key
			{id = 3598, count = 7}, -- a cookie
		},
	},
	[1016] = {
		storageValue = 16,
		item = {id = 2970, keynumber = 3802}, -- a copper key
	},
	[1017] = {
		storageValue = 17,
		item = {id = 3587, count = 1}, -- a banana
	},
	[1018] = {
		storageValue = 18,
		item = {id = 2821, count = 1, text = "Hardek *\nBozo *\nSam ****\nOswald \nPartos ***\nQuentin *\nTark ***\nHarsky ***\nStutch *\nFerumbras * \nFrodo ** \nNoodles **** \n"}, -- a book
	},
	[1019] = {
		storageValue = 19,
		item = {id = 2970, keynumber = 4601}, -- a copper key
	},
	[1020] = {
		storageValue = 20,
		item = {id = 2854, count = 1}, -- a backpack
		content = {
			{id = 2905, count = 1}, -- a plate
			{id = 2881, count = 1}, -- a cup
			{id = 2856, count = 1}, -- a present
			{id = 2882, count = 1}, -- a jug
		},
	},
	[1021] = {
		storageValue = 21,
		item = {id = 3358, count = 1}, -- a chain armor
	},
	[1022] = {
		storageValue = 22,
		item = {id = 3354, count = 1}, -- a brass helmet
	},
	[1023] = {
		storageValue = 23,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3447, count = 12}, -- an arrow
			{id = 3031, count = 40}, -- a gold coin
		},
	},
	[1024] = {
		storageValue = 24,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3374, count = 1}, -- a legion helmet
			{id = 3430, count = 1}, -- a copper shield
		},
	},
	[1025] = {
		storageValue = 25,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3031, count = 50}, -- a gold coin
			{id = 1781, count = 5}, -- a small stone
			{id = 3551, count = 1}, -- sandals
		},
	},
	[1026] = {
		storageValue = 26,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 2874, subtype = 9}, -- a vial
			{id = 2992, count = 4}, -- a snowball
			{id = 3466, count = 1}, -- a pan
		},
	},
	[1027] = {
		storageValue = 27,
		item = {id = 2984, count = 1}, -- a honey flower
	},
	[1028] = {
		storageValue = 28,
		item = {id = 2969, keynumber = 4603}, -- a silver key
	},
	[1029] = {
		storageValue = 29,
		item = {id = 3367, count = 1}, -- a viking helmet
	},
	[1030] = {
		storageValue = 30,
		item = {id = 3300, count = 1}, -- a katana
	},
	[1031] = {
		storageValue = 31,
		item = {id = 3462, count = 1}, -- a small axe
	},
	[1032] = {
		storageValue = 32,
		item = {id = 3483, count = 1}, -- a fishing rod
	},
	[1033] = {
		storageValue = 33,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3448, count = 4}, -- a poison arrow
			{id = 3447, count = 10}, -- an arrow
		},
	},
	[1034] = {
		storageValue = 34,
		item = {id = 3283, count = 1}, -- a carlin sword
	},
	[1035] = {
		storageValue = 35,
		item = {id = 3292, count = 1}, -- a combat knife
	},
	[1036] = {
		storageValue = 36,
		item = {id = 2970, keynumber = 3899}, -- a copper key
	},
	[1037] = {
		storageValue = 37,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3350, count = 1}, -- a bow
			{id = 3448, count = 5}, -- a poison arrow
			{id = 2874, subtype = 10}, -- a vial
			{id = 2874, subtype = 11}, -- a vial
		},
	},
	[1038] = {
		storageValue = 38,
		item = {id = 2969, keynumber = 3650}, -- a silver key
	},
	[1039] = {
		storageValue = 39,
		item = {id = 2969, keynumber = 3610}, -- a silver key
	},
	[1040] = {
		storageValue = 40,
		item = {id = 2969, keynumber = 3701}, -- a silver key
	},
	[1041] = {
		storageValue = 41,
		-- a wand of cosmic energy; 7.4: a wooden wand (docs/740.md)
		item = {id = MECHANICS_VERSION == 740 and 3065 or 3073, count = 1},
	},
	[1042] = {
		storageValue = 42,
		item = {id = 3035, count = 100}, -- a platinum coin
	},
	[1043] = {
		storageValue = 43,
		item = {id = 3034, count = 32}, -- a talon
	},
	[1044] = {
		storageValue = 44,
		item = {id = 3215, count = 1}, -- a phoenix egg
	},
	[1046] = {
		storageValue = 46,
		item = {id = 2821, count = 1, text = "<you recognize a torn diary of some sort>\n... Now I have the information I needed so much. It cost me a fortune, but my love is with it. The evil Minz hid my beloved Caramellia in a tower in the femur hills, I will travel ...\n... almost killed me but i made it to the tower. Sadly the druid enchanted the area with some nature-magic and the grass is almost impassable ... \n... met a wandering elf and bought a machete. Now I will be able ... \n... not possible! I am not trained enough to cut the fast growing grass away quick enough to clear a path to the tower ... \n... will hide for the night in a nearby cave I have spotted this morning while passing by and will tomorrow travel to the town to improve my grass-cutting-skill. I am sure if I am more familiar with that I will make it!"}, -- a book
	},
	[1049] = {
		storageValue = 49,
		item = {id = 2969, keynumber = 5010}, -- a silver key
	},
	[1050] = {
		storageValue = 50,
		item = {id = 3419, count = 1}, -- a crown shield
	},
	[1051] = {
		storageValue = 51,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3114, count = 1}, -- a skull
			{id = 3034, count = 2}, -- a talon
			{id = 3049, count = 1}, -- a stealth ring
			{id = 3115, count = 1}, -- a bone
			{id = 2972, keynumber = 6010}, -- a golden key
		},
	},
	[1052] = {
		storageValue = 52,
		item = {id = 2970, keynumber = 4501}, -- a copper key
	},
	[1053] = {
		storageValue = 53,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 2970, keynumber = 4502}, -- a copper key
			{id = 3031, count = 33}, -- a gold coin
			{id = 3147, count = 1}, -- a blank rune
			{id = 3298, count = 4}, -- a throwing knife
			{id = 3384, count = 1}, -- a dark helmet
		},
	},
	[1054] = {
		storageValue = 54,
		item = {id = 2970, keynumber = 4503}, -- a copper key
	},
	[1055] = {
		storageValue = 55,
		item = {id = 2969, keynumber = 3600}, -- a silver key
	},
	[1056] = {
		storageValue = 56,
		item = {id = 2969, keynumber = 3620}, -- a silver key
	},
	[1057] = {
		storageValue = 57,
		item = {id = 2969, keynumber = 3667}, -- a silver key
	},
	[1058] = {
		storageValue = 58,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3579, count = 2}, -- salmon
		},
	},
	[1059] = {
		storageValue = 59,
		item = {id = 3272, count = 1}, -- a rapier
	},
	[1060] = {
		storageValue = 60,
		item = {id = 2955, count = 1}, -- a fanfare
	},
	[1061] = {
		storageValue = 61,
		item = {id = 2973, keynumber = 3520}, -- a bone key
	},
	[1065] = {
		storageValue = 65,
		item = {id = 3723, count = 1}, -- a white mushroom
	},
	[1067] = {
		storageValue = 67,
		item = {id = 3351, count = 1}, -- a steel helmet
	},
	[1068] = {
		storageValue = 68,
		item = {id = 2815, count = 1, text = "Looks like the fox is out!\nMore luck next time!\nSigned:\nthe horned fox"}, -- a scroll
	},
	[1069] = {
		storageValue = 69,
		item = {id = 3310, count = 1}, -- an iron hammer
	},
	[1070] = {
		storageValue = 70,
		item = {id = 3031, count = 56}, -- a gold coin
	},
	[1071] = {
		storageValue = 71,
		item = {id = 3031, count = 47}, -- a gold coin
	},
	[1072] = {
		storageValue = 72,
		item = {id = 3425, count = 1}, -- a dwarven shield
	},
	[1073] = {
		storageValue = 73,
		item = {id = 3282, count = 1}, -- a morning star
	},
	[1074] = {
		storageValue = 74,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 2874, subtype = 10}, -- a vial
			{id = 3147, count = 1}, -- a blank rune
			{id = 3059, count = 1}, -- a spellbook
		},
	},
	[1075] = {
		storageValue = 75,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3028, count = 2}, -- a small diamond
			{id = 3031, count = 100}, -- a gold coin
		},
	},
	[1076] = {
		storageValue = 76,
		item = {id = 2969, keynumber = 3008}, -- a silver key
	},
	[1077] = {
		storageValue = 77,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3297, count = 1}, -- a serpent sword
			{id = 3284, charges = 1}, -- an ice rapier
		},
	},
	[1078] = {
		storageValue = 78,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3081, charges = 5}, -- a stone skin amulet
			{id = 3051, count = 1}, -- an energy ring
		},
	},
	[1079] = {
		storageValue = 79,
		item = {id = 2854, count = 1}, -- a backpack
		content = {
			{id = 3299, count = 1}, -- a poison dagger
			{id = 3299, count = 1}, -- a poison dagger
			{id = 3448, count = 30}, -- a poison arrow
		},
	},
	[1080] = {
		storageValue = 80,
		item = {id = 3317, count = 1}, -- a barbarian axe
	},
	[1081] = {
		storageValue = 81,
		item = {id = 3307, count = 1}, -- a scimitar
	},
	[1082] = {
		storageValue = 82,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3031, count = 98}, -- a gold coin
			{id = 3031, count = 77}, -- a gold coin
			{id = 3026, count = 3}, -- a white pearl
		},
	},
	[1083] = {
		storageValue = 83,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3147, count = 1}, -- a blank rune
			{id = 3147, count = 1}, -- a blank rune
			{id = 3147, count = 1}, -- a blank rune
		},
	},
	[1084] = {
		storageValue = 84,
		item = {id = 3054, charges = 200}, -- a silver amulet
	},
	[1085] = {
		storageValue = 85,
		item = {id = 3409, count = 1}, -- a steel shield
	},
	[1086] = {
		storageValue = 86,
		item = {id = 3083, charges = 150}, -- a garlic necklace
	},
	[1087] = {
		storageValue = 87,
		item = {id = 3372, count = 1}, -- brass legs
	},
	[1088] = {
		storageValue = 88,
		item = {id = 3076, count = 1}, -- a crystal ball
	},
	[1089] = {
		storageValue = 89,
		item = {id = 3053, count = 1}, -- a time ring
	},
	[1090] = {
		storageValue = 90,
		item = {id = 3082, charges = 50}, -- an elven amulet
	},
	[1091] = {
		storageValue = 91,
		item = {id = 2854, count = 1}, -- a backpack
		content = {
			{id = 2874, subtype = 11}, -- a vial
			{id = 2874, subtype = 10}, -- a vial
			{id = 3449, count = 30}, -- a burst arrow
			{id = 3448, count = 60}, -- a poison arrow
		},
	},
	[1092] = {
		storageValue = 92,
		item = {id = 2854, count = 1}, -- a backpack
		content = {
			{id = 3350, count = 1}, -- a bow
			{id = 3029, count = 2}, -- a small sapphire
		},
	},
	[1093] = {
		storageValue = 93,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 2989, count = 1}, -- a wooden doll
			{id = 3004, count = 1}, -- a wedding ring
			{id = 3463, count = 1}, -- a mirror
		},
	},
	[1094] = {
		storageValue = 94,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3031, count = 76}, -- a gold coin
			{id = 3147, count = 1}, -- a blank rune
			{id = 3147, count = 1}, -- a blank rune
			{id = 3147, count = 1}, -- a blank rune
		},
	},
	[1095] = {
		storageValue = 95,
		item = {id = 3285, count = 1}, -- a longsword
	},
	[1096] = {
		storageValue = 96,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3207, count = 1}, -- the skull of Ratha
			{id = 3026, count = 1}, -- a white pearl
		},
	},
	[1097] = {
		storageValue = 97,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3012, count = 1}, -- a wolf tooth chain
			{id = 3097, count = 1}, -- a dwarven ring
		},
	},
	[1098] = {
		storageValue = 98,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3008, count = 1}, -- a crystal necklace
			{id = 3027, count = 2}, -- a black pearl
			{id = 3031, count = 100}, -- a gold coin
		},
	},
	[1099] = {
		storageValue = 99,
		item = {id = 2854, count = 1}, -- a backpack
		content = {
			{id = 3046, count = 1}, -- a magic light wand
			{id = 3092, count = 1}, -- an axe ring
			{id = 3147, count = 1}, -- a blank rune
		},
	},
	[1100] = {
		storageValue = 100,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3377, count = 1}, -- a scale armor
		},
	},
	[1106] = {
		storageValue = 106,
		item = {id = 3421, count = 1}, -- a dark shield
	},
	[1107] = {
		storageValue = 107,
		item = {id = 3305, count = 1}, -- a battle hammer
	},
	[1108] = {
		storageValue = 108,
		item = {id = 3383, count = 1}, -- a dark armor
	},
	[1109] = {
		storageValue = 109,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3052, count = 1}, -- a life ring
			{id = 3085, charges = 200}, -- a dragon necklace
		},
	},
	[1110] = {
		storageValue = 110,
		item = {id = 3357, count = 1}, -- a plate armor
	},
	[1111] = {
		storageValue = 111,
		item = {id = 3084, charges = 250}, -- a protection amulet
	},
	[1112] = {
		storageValue = 112,
		item = {id = 3049, count = 1}, -- a stealth ring
	},
	[1113] = {
		storageValue = 113,
		item = {id = 3026, count = 3}, -- a white pearl
	},
	[1114] = {
		storageValue = 114,
		item = {id = 3301, count = 1}, -- a broadsword
	},
	[1115] = {
		storageValue = 115,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3028, count = 3}, -- a small diamond
			{id = 3030, count = 2}, -- a small ruby
			{id = 3017, count = 1}, -- a silver brooch
		},
	},
	[1116] = {
		storageValue = 116,
		item = {id = 3031, count = 100}, -- a gold coin
	},
	[1117] = {
		storageValue = 117,
		item = {id = 3208, count = 1}, -- a giant smithhammer
	},
	[1118] = {
		storageValue = 118,
		item = {id = 3034, count = 1}, -- a talon
	},
	[1119] = {
		storageValue = 119,
		item = {id = 2821, count = 1, text = "Diary of Hengis Wulfson\n...\nI can only hope I can escape the \ncyclops someday. For now I have \noccupied their chief with an attempt \nto learn to read and write, but for \nhow long?\nI'm so desperate. \nWhat a foolish idea to travel here to \nsearch the famous treasures of this \nancient, knightly order. \nI wish I had never heard about it. \nI wish I had never sung that song. \nNo clue how many unfortunate souls I have lured to death with it.\n"}, -- a book
	},
	[1120] = {
		storageValue = 120,
		item = {id = 3032, count = 2}, -- a small emerald
	},
	[1121] = {
		storageValue = 121,
		item = {id = 2854, count = 1}, -- a backpack
		content = {
			{id = 3506, count = 1, text = "Dear Muriel!\nMy apprentice behaves strange lately. \nI fear he has something evil in mind. \nHe must have stolen the books about \nnecromancy you were missing after \nour last visit but I have no proof yet. \nThank the gods he knows not about \nthe fountain of life and the caves of \ninferno yet. I will send Laira to town in \nsome days, since i think she's in danger \nif I'm right about Porgol. \n\nYour Friend, \nArcian"}, -- a stamped letter
			{id = 3285, count = 1}, -- a longsword
			{id = 3353, count = 1}, -- an iron helmet
			{id = 3361, count = 1}, -- a leather armor
			{id = 3155, charges = 1}, -- a spell rune
			{id = 3123, count = 1}, -- worn leather boots
		},
	},
	[1122] = {
		storageValue = 122,
		item = {id = 3320, count = 1}, -- a fire axe
	},
	[1123] = {
		storageValue = 123,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3098, count = 1}, -- a ring of healing
			{id = 3085, charges = 200}, -- a dragon necklace
			{id = 3028, count = 7}, -- a small diamond
		},
	},
	[1124] = {
		storageValue = 124,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 2821, count = 1, text = "This is the Journal of Krendorak, \nthe last of the Nightmare Knights:\n\nI tried to discover the secret of \nmy ancestors, but I failed. \nThe damned dragons tricked me! \nI escaped but I know I'm mortaly \nwounded. Even if I could get out off here, \nI will never make it to Knightwatch Tower \nto use its secret to resupply. Since \nnow that Camdrek is dead I will never be \nable to open it...\nIt is so hot, my sight is fading...\nMay the gods forgive my failing...\n"}, -- a book
			{id = 3271, count = 1}, -- a spike sword
			{id = 3085, charges = 200}, -- a dragon necklace
			{id = 3048, charges = 20}, -- a might ring
			{id = 2971, keynumber = 3702}, -- a crystal key
		},
	},
	[1125] = {
		storageValue = 125,
		item = {id = 3050, count = 1}, -- a power ring
	},
	[1126] = {
		storageValue = 126,
		item = {id = 3056, charges = 200}, -- a bronze amulet
	},
	[1127] = {
		storageValue = 127,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3436, count = 1}, -- a medusa shield
			{id = 3567, count = 1}, -- a blue robe
			{id = 3324, count = 1}, -- a skull staff
		},
	},
	[1128] = {
		storageValue = 128,
		item = {id = 3266, count = 1}, -- a battle axe
	},
	[1129] = {
		storageValue = 129,
		item = {id = 2970, keynumber = 3303}, -- a copper key
	},
	[1130] = {
		storageValue = 130,
		item = {id = 2970, keynumber = 3301}, -- a copper key
	},
	[1131] = {
		storageValue = 131,
		item = {id = 2969, keynumber = 3302}, -- a silver key
	},
	[1132] = {
		storageValue = 132,
		item = {id = 2972, keynumber = 3304}, -- a golden key
	},
	[1133] = {
		storageValue = 133,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3039, count = 1}, -- a red gem
			{id = 3295, count = 1}, -- a bright sword
		},
	},
	[1134] = {
		storageValue = 134,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3097, count = 1}, -- a dwarven ring
			{id = 3028, count = 1}, -- a small diamond
			{id = 3029, count = 1}, -- a small sapphire
		},
	},
	[1135] = {
		storageValue = 135,
		item = {id = 3279, count = 1}, -- a war hammer
	},
	[1136] = {
		storageValue = 136,
		item = {id = 3323, count = 1}, -- a dwarven axe
	},
	[1137] = {
		storageValue = 137,
		item = {id = 3391, count = 1}, -- a crusader helmet
	},
	[1138] = {
		storageValue = 138,
		item = {id = 3046, count = 1}, -- a magic light wand
	},
	[1139] = {
		storageValue = 139,
		item = {id = 3209, count = 1}, -- a voodoodoll
	},
	[1140] = {
		storageValue = 140,
		item = {id = 3093, count = 1}, -- a club ring
	},
	[1141] = {
		storageValue = 141,
		item = {id = 3083, charges = 150}, -- a garlic necklace
	},
	[1142] = {
		storageValue = 142,
		item = {id = 3030, count = 2}, -- a small ruby
	},
	[1143] = {
		storageValue = 143,
		item = {id = 3028, count = 1}, -- a small diamond
	},
	[1144] = {
		storageValue = 144,
		item = {id = 3287, count = 10}, -- a throwing star
	},
	[1145] = {
		storageValue = 145,
		item = {id = 3029, count = 4}, -- a small sapphire
	},
	[1146] = {
		storageValue = 146,
		item = {id = 3356, count = 1}, -- a devil helmet
	},
	[1147] = {
		storageValue = 147,
		item = {id = 3269, count = 1}, -- a halberd
	},
	[1148] = {
		storageValue = 148,
		item = {id = 3081, charges = 5}, -- a stone skin amulet
	},
	[1149] = {
		storageValue = 149,
		item = {id = 3210, count = 1}, -- a hat of the mad
	},
	[1150] = {
		storageValue = 150,
		item = {id = 3014, count = 1}, -- a star amulet
	},
	[1151] = {
		storageValue = 151,
		item = {id = 3380, count = 1}, -- a noble armor
	},
	[1152] = {
		storageValue = 152,
		item = {id = 3385, count = 1}, -- a crown helmet
	},
	[1153] = {
		storageValue = 153,
		item = {id = 3734, count = 1}, -- a blood herb
	},
	[1154] = {
		storageValue = 154,
		item = {id = 3381, count = 1}, -- a crown armor
	},
	[1155] = {
		storageValue = 155,
		item = {id = 3314, count = 1}, -- a naginata
	},
	[1156] = {
		storageValue = 156,
		item = {id = 3313, count = 1}, -- an obsidian lance
	},
	[1157] = {
		storageValue = 157,
		item = {id = 3433, count = 1}, -- a griffin shield
	},
	[1158] = {
		storageValue = 158,
		item = {id = 3323, count = 1}, -- a dwarven axe
	},
	[1159] = {
		storageValue = 159,
		item = {id = 2822, count = 1, text = "*You see a map of our world Tibia*"}, -- a map
	},
	[1160] = {
		storageValue = 160,
		item = {id = 2823, count = 1, text = "*You see a map of the surface of the Fields of Glory. There are many red lines and two golden points on it. You wonder what their meaning is.*"}, -- a map
	},
	[1161] = {
		storageValue = 161,
		item = {id = 2848, count = 1}, -- a purple tome
	},
	[1162] = {
		storageValue = 162,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3155, charges = 2}, -- a spell rune
			{id = 2819, count = 1, text = "Dear Gelunidas,\nI request that you send me the twinkiller-rune I ordered some months ago immediately. If I am convinced that they work as promised I will order them in greater numbers. They might be handy in my next schemes. As this letter should show you, the tales of my death are wildly exagerated. I hope you and your warlock brethren did not think you get off the hook that easy? If you don't work on the stuff I ordered and I do not receive the stuff I ordered in time, be prepared for a visit. You won't like my new friends that I would introduce to you.\n\nFerumbras"}, -- a parchment
		},
	},
	[1163] = {
		storageValue = 163,
		item = {id = 3068, count = 1}, -- a crystal wand
	},
	[1164] = {
		storageValue = 164,
		item = {id = 3049, count = 1}, -- a stealth ring
	},
	[1165] = {
		storageValue = 165,
		item = {id = 3051, count = 1}, -- an energy ring
	},
	[1166] = {
		storageValue = 166,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3055, count = 1}, -- a platinum amulet
			{id = 3052, count = 1}, -- a life ring
			{id = 3007, count = 1}, -- a crystal ring
			{id = 3028, count = 3}, -- a small diamond
			{id = 3029, count = 4}, -- a small sapphire
		},
	},
	[1167] = {
		storageValue = 167,
		item = {id = 3315, count = 1}, -- a guardian halberd
	},
	[1168] = {
		storageValue = 168,
		item = {id = 3420, count = 1}, -- a demon shield
	},
	[1169] = {
		storageValue = 169,
		item = {id = 3360, count = 1}, -- a golden armor
	},
	[1170] = {
		storageValue = 170,
		item = {id = 3428, count = 1}, -- a tower shield
	},
	[1171] = {
		storageValue = 171,
		item = {id = 3369, count = 1}, -- a warrior helmet
	},
	[1172] = {
		storageValue = 172,
		item = {id = 3318, count = 1}, -- a knight axe
	},
	[1173] = {
		storageValue = 173,
		item = {id = 3082, charges = 50}, -- an elven amulet
	},
	[1174] = {
		storageValue = 174,
		item = {id = 3097, count = 1}, -- a dwarven ring
	},
	[1175] = {
		storageValue = 175,
		item = {id = 2972, keynumber = 3980}, -- a golden key
	},
	[1176] = {
		storageValue = 176,
		item = {id = 3302, count = 1}, -- a dragon lance
	},
	[1177] = {
		storageValue = 177,
		item = {id = 3434, count = 1}, -- a vampire shield
	},
	[1178] = {
		storageValue = 178,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3078, count = 1}, -- a mysterious fetish
			{id = 3027, count = 1}, -- a black pearl
			{id = 3058, count = 1}, -- a strange symbol
		},
	},
	[1179] = {
		storageValue = 179,
		item = {id = 3039, count = 1}, -- a red gem
	},
	[1180] = {
		storageValue = 180,
		item = {id = 3093, count = 1}, -- a club ring
	},
	[1181] = {
		storageValue = 181,
		item = {id = 3160, charges = 3}, -- a spell rune
	},
	[1182] = {
		storageValue = 182,
		item = {id = 2857, count = 1}, -- a bag
		content = {
			{id = 2874, subtype = 10}, -- a vial
			{id = 2874, subtype = 10}, -- a vial
			{id = 2874, subtype = 10}, -- a vial
			{id = 2874, subtype = 10}, -- a vial
			{id = 2874, subtype = 10}, -- a vial
		},
	},
	[1183] = {
		storageValue = 183,
		item = {id = 3053, count = 1}, -- a time ring
	},
	[1184] = {
		storageValue = 184,
		item = {id = 3091, count = 1}, -- a sword ring
	},
	[1185] = {
		storageValue = 185,
		item = {id = 3004, count = 1}, -- a wedding ring
	},
	[1186] = {
		storageValue = 186,
		item = {id = 3085, charges = 200}, -- a dragon necklace
	},
	[1187] = {
		storageValue = 187,
		item = {id = 3387, count = 1}, -- a demon helmet
	},
	[1188] = {
		storageValue = 188,
		item = {id = 3420, count = 1}, -- a demon shield
	},
	[1189] = {
		storageValue = 189,
		item = {id = 3554, count = 1}, -- steel boots
	},
	[1190] = {
		storageValue = 190,
		item = {id = 3035, count = 100}, -- a platinum coin
	},
	[1191] = {
		storageValue = 191,
		item = {id = 2857, count = 1}, -- a bag
		content = {
			{id = 3098, count = 1}, -- a ring of healing
			{id = 3084, charges = 250}, -- a protection amulet
			{id = 3077, count = 1}, -- an ankh
			{id = 3046, count = 1}, -- a magic light wand
		},
	},
	[1192] = {
		storageValue = 192,
		item = {id = 2969, keynumber = 4055}, -- a silver key
	},
	[1193] = {
		storageValue = 193,
		item = {id = 3081, charges = 5}, -- a stone skin amulet
	},
	[1194] = {
		storageValue = 194,
		item = {id = 3049, count = 1}, -- a stealth ring
	},
	[1195] = {
		storageValue = 195,
		item = {id = 3428, count = 1}, -- a tower shield
	},
	[1196] = {
		storageValue = 196,
		item = {id = 3281, count = 1}, -- a giant sword
	},
	[1197] = {
		storageValue = 197,
		item = {id = 3079, count = 1}, -- boots of haste
	},
	[1198] = {
		storageValue = 198,
		item = {id = 3035, count = 100}, -- a platinum coin
	},
	[1200] = {
		storageValue = 200,
		item = {id = 3318, count = 1}, -- a knight axe
	},
	[1201] = {
		storageValue = 201,
		item = {id = 3370, count = 1}, -- a knight armor
	},
	[1202] = {
		storageValue = 202,
		item = {id = 3280, count = 1}, -- a fire sword
	},
	--[[[1203] = {
		storageValue = 203,
		item = {id = 2856, count = 1}, -- a present
		content = {
			{id = 3213, count = 1}, -- an annihilation bear
		},
	},]]--
	[1206] = {
		storageValue = 206,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3033, count = 2}, -- a small amethyst
			{id = 2953, count = 1}, -- panpipes
			{id = 3050, count = 1}, -- a power ring
		},
	},
	[1207] = {
		storageValue = 207,
		item = {id = 2854, count = 1}, -- a backpack
		content = {
			{id = 3122, count = 1}, -- a dirty cape
			{id = 3123, count = 1}, -- worn leather boots
			{id = 3212, count = 1, text = "<the text seems to be a mostly ruined diary of some sort, found on the body of a dead monk. Most passages make no sense at all to you>\n... abbot still clueless abour my ...\n...\nAfter all those perils and puzzels I have located the throne of darkness at last. I will lead ...\n...\n... crypts and monsters ... found one of the caged demons that seem to be leached as a powersupply of some sort ...\n...\n... switches on the end of the scorpion path and the lair of the wicked web ... \n... died but I could make it to the throne. My wards are holding the howling ghosts and spectres at bay for now and I prepare to unleash the powers of the throne ... \n...\n... still impossible! My wards are fading and the ancient spirits feel that they will soon claim another victory. I failed the brotherhood and will soon join the howling hords in their eternal torment and madness. ...\n...\nhas stoped. I KNOW they are coming after me now. I can see the flickering of the shadows as they aproach. THEY ARE COMING"}, -- a monks diary
			{id = 3121, count = 1}, -- a torn book
		},
	},
	[1208] = {
		storageValue = 208,
		item = {id = 2969, keynumber = 5010}, -- a silver key
	},
	[1209] = {
		storageValue = 209,
		item = {id = 2821, count = 1, text = "The riddle\n\nOnce upon a time, there have been a knight, a druid, a paladin and a sorcerer that survived the great battle upon the fields of glory. Some of them were wounded, some not. All were deadly tired. They had to escape from a hord of orcs, a whole tribe with more then 35 fighters. Late in the night, they came to a huge bridge, or at least the rest of a once mighty bridge. It was small and seemed to be not very save. The sorcerer screamed some loud and mighty words and for a second the bridge glew in a blue light.\n \"I see\"  the sorcerer said, \"that this bridge will break down and fall into the water within 60 minutes. So we have to hurry up. It will only hold two of us at the same time and it is a long bridge. The wounded knight will need 25 minutes to go over the bridge, and it will take me 20. The paladin can go faster, so he will be on the other side within 10 minutes.\" \nPointing at the druid he said: \"And you can use your spell to move faster. You will need only 5 minutes.\"\n \"Ok then, let´s go! Don´t waste time\" shouted the knight and started to go. But then he stopped. \"I can´t see anything. The bridge is dangerous. We will need your magic light wand to cross it. Without light we will fall down in the cold and deep water. So always someone has to return to bring back the wand of light to the others.\"\n \"What shall we do now?\" asked the paladin \"How can we all reach the other side before the evil orcs will get us? I have no arrow left and we can´t fight them! In which order we have to pass the bridge? Who should go first?\"\nThe druid started to grumbel: \"Let me say k for knight, d for druid, s for sorcerer, p for paladin. hmmm.... and now let me thing: \n\ndk-d-dp- \n\nand hmmmm nonono.\n\n\nHmmmmmmmmmmmmmmmmmmm.\"\n\"Got it!\" the sorcerer screamed. \"Let´s run!\"\n\n"}, -- a book
	},
	[1210] = {
		storageValue = 210,
		item = {id = 2969, keynumber = 4009}, -- a silver key
	},
	[1213] = {
		storageValue = 213,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3449, count = 12}, -- a burst arrow
			{id = 3450, count = 5}, -- a power bolt
		},
	},
	[1214] = {
		storageValue = 214,
		item = {id = 2821, count = 1, text = "... the dreammaster retreated to the world behind the curtains of awareness, I cant reach him, now that the last hall of dreams is lost to the forces of evil. I sealed Goshnar's grave so noone can enter the pits without knowledge of our secret. I will try to retreat to knightwatch tower and wait for a dreamer in possession of the key, so we can travel one of the dreampaths to a safer place to regroup and plan a counterattack. I fear we have to recruit new members and there is only little time left to train them. I hope Taciror will not waste our last forces in a futile attack on the ruthless seven. Our order has never truly recovered from the losses in our war against Goshnar and his undead hordes. Now with the death of our leaders and best warriors in the attack of the demonic forces we don't stand a chance against our enemies. Our only hope is to gather new forces and retake the chamber of dreams. Of couse I know the right method to distract hugo long enough to get past him. The dreammaster is important to teach our recruits in the old ways and the art of dreamwalking. We need a leader for our cause and we need him bad. Headless we will fail and fall. It's already uncertain who took the nightmare chronicles out of the pits and I have no idea where they hid them. They are fighting about power and influence but unity is the key to success. Our whole order is centred about unity. All our rituals and procedures rooted on unity and sharing, they can't neglect it."}, -- a book
	},
	[1215] = {
		storageValue = 215,
		item = {id = 3265, count = 1}, -- a two handed sword
	},
	[1216] = {
		storageValue = 216,
		item = {id = 2859, count = 1}, -- a bag
		content = {
			{id = 2949, count = 1}, -- a lyre
			{id = 3059, count = 1}, -- a spellbook
			{id = 3083, charges = 150}, -- a garlic necklace
			{id = 3035, count = 5}, -- a platinum coin
			{id = 3053, count = 1}, -- a time ring
		},
	},
	[1221] = {
		storageValue = 221,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 2969, keynumber = 3350}, -- a silver key
			{id = 2815, count = 1, text = "I have to hide that key better. One of that greedy adventurers that came here seemingly out of nowhere and refused to tell me how he got here stole it and disturbed the contemplation of the brothers upstairs. Gladly they could defeat him. When will those people learn some respect. How could they think there would anything valuable? The next intruders will pay a bitter price for such an act of evil!"}, -- a scroll
		},
	},
	[1223] = {
		storageValue = 223,
		item = {id = 2920, count = 1}, -- a torch
	},
	[1224] = {
		storageValue = 224,
		item = {id = 3379, count = 1}, -- a doublet
	},
	[1225] = {
		storageValue = 225,
		item = {id = 3205, count = 1}, -- a family brooch
	},
	[1226] = {
		storageValue = 226,
		item = {id = 2969, keynumber = 5000}, -- a silver key
	},
	[1232] = {
		storageValue = 232,
		item = {id = 3218, count = 1}, -- a present
	},
	[1243] = {
		storageValue = 243,
		item = {id = 3219, count = 1}, -- Waldos Posthorn
	},
	[1247] = {
		storageValue = 247,
		item = {id = 3217, count = 1}, -- a letterbag
	},
	[1253] = {
		storageValue = 253,
		item = {id = 2853, count = 1}, -- a bag
		content = {
			{id = 3097, count = 1}, -- a dwarven ring
			{id = 3029, count = 2}, -- a small sapphire
			{id = 3083, charges = 150}, -- a garlic necklace
		},
	},
	[1254] = {
		storageValue = 254,
		item = {id = 3271, count = 1}, -- a spike sword
	},
	[1255] = {
		storageValue = 255,
		item = {id = 2821, count = 1, text = "If you found this in a corpse behind a questdoor, its a bug. Please report it."}, -- a book
	},
	[1257] = {
		storageValue = 257,
		item = {id = 3026, count = 1}, -- a white pearl
	},
	[1261] = {
		storageValue = 261,
		item = {id = 3222, count = 1}, -- a helmet ornament
	},
	[1262] = {
		storageValue = 262,
		item = {id = 3223, count = 1}, -- a gem holder
	},
	[1263] = {
		storageValue = 263,
		item = {id = 3224, count = 1}, -- a right horn
	},
	[1264] = {
		storageValue = 264,
		item = {id = 3225, count = 1}, -- a left horn
	},
	[1265] = {
		storageValue = 265,
		item = {id = 3226, count = 1}, -- a damaged helmet
	},
	[1266] = {
		storageValue = 266,
		item = {id = 3227, count = 1}, -- a helmet piece
	},
	[1267] = {
		storageValue = 267,
		item = {id = 3228, count = 1}, -- a helmet adornement
	},
	[1268] = {
		storageValue = 268,
		item = {id = 2816, count = 1, text = "...so Margathla revealed him one of the secrets he guarded. A secret long thought to be forgotten. And so he forged the parts of the mask and assembled it on the demonic altar he secretly built in the centre of the complex beneath the great pyramid that was supposed to become the final resting place of his father. The magic of the altar was that strong, that its power could fuse the parts to become the famous helmet of the ancients, when they even came close to it. He crafted eight helmets for him and his allies. His own helmet was imbued with the eternal power of a soul ruby, but his co-conspirators had to rely on ordinary rubies to obtain at least a fraction of the power of their master\194\146s helmet. Each of them was granted the secret to forge a single part of the helmet. Arkhothep knew they would never share their knowledge with each other and their greed would lead them to diffuse their energies to plot against each other instead of working against him."}, -- a book
	},
	[1269] = {
		storageValue = 269,
		item = {id = 2816, count = 1, text = "In ancient tombs beneath the burning endless sands\n\nWhere neither sunlight reaches nor the pale-faced moon\n\nThe whispers of the long deceased traitors dance\nBloodthirsty creatures screeching an unholy tune\n\nDark are the mysteries surrounded by doomed cries\n\nUncurtained to the warriors of righteous mind\n\nWho well-prepared with magic, sharpened blade and eyes\n\nStep through the doors and leave their mortal fear behind."}, -- a book
	},
	[1290] = {
		storageValue = 290,
		item = {id = 3397, count = 1}, -- a dwarven armor
	},
	[1291] = {
		storageValue = 291,
		item = {id = 2973, keynumber = 5050}, -- a bone key
	},
	[1292] = {
		storageValue = 292,
		item = {id = 3044, count = 2}, -- an elephant tusk
	},
	[1294] = {
		storageValue = 294,
		item = {id = 4827, count = 1}, -- whisper moss
	},
	[1295] = {
		storageValue = 295,
		item = {id = 4831, count = 1}, -- an old parchment
	},
	[1298] = {
		storageValue = 298,
		item = {id = 4832, count = 1}, -- a giant ape's hair
	},
	[1312] = {
		storageValue = 312,
		item = {id = 4844, count = 1}, -- an elven poetry book
	},
	[1314] = {
		storageValue = 314,
		item = {id = 4841, count = 1}, -- a memory stone
	},
	[1319] = {
		storageValue = 319,
		item = {id = 4836, count = 1}, -- a spectral dress
	},
	[1324] = {
		storageValue = 324,
		item = {id = 4839, count = 1}, -- a hydra egg
	},
	[1326] = {
		storageValue = 326,
		item = {id = 4834, count = 1}, -- a family brooch
	},
	[1328] = {
		storageValue = 328,
		item = {id = 4847, count = 1}, -- a funeral urn
	},
	[1329] = {
		storageValue = 329,
		item = {id = 4846, count = 1}, -- a wrinkled parchment
	},
	[1330] = {
		storageValue = 330,
		item = {id = 4838, count = 1}, -- strange powder
	},
	[1331] = {
		storageValue = 331,
		item = {id = 4829, count = 1}, -- a witches cap mushroom
	},
	[1332] = {
		storageValue = 332,
		item = {id = 4871, count = 1}, -- an explorer brooch
	},
}

-- Annihilator Rewards
local demonArmorQuest = {
	storageValue = 203,
	item = {id = 3388, count = 1}, -- a demon armor
}

local magicSwordQuest = {
	storageValue = 203,
	item = {id = 3288, count = 1}, -- a magic sword
}

local stonecutterAxeQuest = {
	storageValue = 203,
	item = {id = 3319, count = 1}, -- a stonecutter axe
}

local annihilationBearQuest = {
	storageValue = 203,
	item = {id = 2856, count = 1}, -- a present
	content = {
		{id = 3213, count = 1}, -- an annihilation bear
	},
}

local action = Action()

function action.onUse(player, item, fromPosition, target, toPosition)
	if item:getActionId() == 1203 then -- Annihilator rewards
		if fromPosition.x == 33227 and fromPosition.y == 31656 and fromPosition.z == 13 then
			return onUseQuest(player, item, demonArmorQuest)
		elseif fromPosition.x == 33229 and fromPosition.y == 31656 and fromPosition.z == 13 then
			return onUseQuest(player, item, magicSwordQuest)
		elseif fromPosition.x == 33231 and fromPosition.y == 31656 and fromPosition.z == 13 then
			return onUseQuest(player, item, stonecutterAxeQuest)
		elseif fromPosition.x == 33233 and fromPosition.y == 31656 and fromPosition.z == 13 then
			return onUseQuest(player, item, annihilationBearQuest)
		end
		return true
	end
	
	local chest = chests[item:getActionId()]
	if not chest then
		return false
	end
	
	return onUseQuest(player, item, chest)
end

for i = 1000, 2000, 1 do
	action:aid(i)
end
action:register()
