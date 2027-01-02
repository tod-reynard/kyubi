# Compromises, and which of them are options

Status: the rule is **decided**
([D1200](../architecture.md#decision-records)); the list was gone over
on 2027-01-01 at the owner's request and is kept up to date with each
change. A trade-off is a setting, and its default is the private choice.
What separates a hostile file from the user's data, a mark of security,
and what the system or a library can't do are no settings.

How the list was made: every decision record, the constants of the core
and of the shell, and the settings there are, read on 2027-01-01. What a
record itself says about cost or privacy is not repeated here.

## Made options now

| Compromise | Before | Now |
|---|---|---|
| Who asks homeservers about a person whose panel is open | every account of the profile, which shows a homeserver that two accounts look at the same person | `privacy.people.other_accounts`: only the panel's own account, and the others on "Refresh" ([D1204](../architecture.md#decision-records)) |
| How long decoding processes wait ready | 20 seconds after the last picture, none before the first | as long as Kyubi runs, from its start on: `advanced.decoding.ready` and `ready_minutes` ([D1201](../architecture.md#decision-records)) |
| How many pictures are decoded at once | 3 | `advanced.decoding.at_once`, 1 to 16 (D1201) |
| How large a picture or an animation may be | 8 MB by itself, 64 MB on a click | `messages.media_limits.auto_mb` and `largest_mb`, up to 256 ([D1202](../architecture.md#decision-records)) |
| How large an SVG may be, and how long it may take | 1 MB and 2 seconds | `messages.media_limits.svg_mb` and `svg_seconds`, up to 16 and 30 (D1202) |
| How large a text file may be | 256 KB by itself, 4 MB when opened | `messages.media_limits.text_preview_kb` and `text_mb` (D1202) |
| An encrypted file that several accounts of a profile get | downloaded by each | the same, or once for all of them with `privacy.media.share_downloads` ([D1205](../architecture.md#decision-records)) |
| A WebM video, or another file that Kyubi has no parser for | never sent | sent once the user has confirmed that Kyubi can't say what is hidden in it, or never with `privacy.attachments.unstrippable = refuse` ([D80](../architecture.md#decision-records)) |
| Packed SVG pictures (`.svgz`) | refused | drawn, unpacked in the confined process. No option: nothing is given up ([D1203](../architecture.md#decision-records)) |

## Options already

These are trade-offs too, and were settings before this list.

| Compromise | Setting |
|---|---|
| Media that loads without a click, and from other servers | `privacy.media.autoload`, `privacy.media.autoload_other_servers` |
| Read receipts and typing notices | `privacy.receipts.send`, `privacy.typing.send` |
| What a pointer on a link asks for | `privacy.tooltips.look_up` |
| Downloading one's own older pictures to check them | `privacy.media.check_own` |
| Accounts of one profile that start and stop together | `privacy.timing.within_profile` |
| Profiles that never run at the same time | `privacy.timing.apart` |
| Logs kept in files | `privacy.logs.to_file` |
| The window in screenshots and recordings | `privacy.screen_capture.exclude` |
| Animated pictures | `timeline.animated_images` |
| Post-quantum key exchange | `network.key_exchange` |
| Decrypting messages from devices nobody verified | `encryption.receive_from`, `encryption.send_to` |
| Own accounts that read with each other's keys | `key_pool.enabled`, `key_pool.confirm` |
| Messages kept and indexed for the search | `search.max_disk` and the history settings |
| What a notification shows | `notifications.content`, `notifications.show_encrypted_text`, `notifications.show_room` |

## Could be options

Nothing of privacy rests on these, and each has a usual value that suits
most. They are candidates: one becomes a setting when somebody wants
another value, or when its code is touched anyway.

| Compromise | Value | Record | What another value would give |
|---|---|---|---|
| The size of pictures in the timeline | 320 by 320 design pixels | [D190](../architecture.md#decision-records) | larger ones on a large screen, smaller ones to see more messages. Above 320, pictures need a larger preview than 640 pixels to stay sharp |
| How long Tor stays after its last account | one minute | [D312](../architecture.md#decision-records) | a quicker start the next time, for the memory of the helper |
| Lines of a text file under its message | 10 | [D570](../architecture.md#decision-records) | more or less of the file without opening it |
| Messages a search lists | 200 | [D361](../architecture.md#decision-records) | more, and a slower list |
| How long a room looks for the first unread message | ten pages, 200 events | [D520](../architecture.md#decision-records) | further back in a busy room, with more requests |
| How long a key or click counts as being there | 5 minutes | [D508](../architecture.md#decision-records) | a notification sooner for a message on a screen nobody looks at |
| How many animations play at once | 64, and 256 MB in a window | [D751](../architecture.md#decision-records) | less memory, or more of it |
| How many people a tooltip names | 10 | [D704](../architecture.md#decision-records) | longer lists |
| How often a missing key is asked for | once an hour | [D773](../architecture.md#decision-records) | sooner, with more requests |

## What stays fixed, and why

| Compromise | Why it is no option |
|---|---|
| Every received file has a confined process of its own, which is slower than one for all | It is what keeps a crafted file away from everything else, other files among them ([D841, D850](../architecture.md#decision-records)). With processes that wait ready (D1201) hardly any of the difference is left |
| Decoding on the processor, never on the graphics card | The graphics driver would have to be reachable from the confined process, and a fault in a driver is a fault in the system (D841). 4K at 60 pictures a second plays without it, for about two processor cores ([D1206](../architecture.md#decision-records)). Whether it becomes an option is [Q1390](../open-questions.md#for-the-user) |
| What a decoding process may take: 768 MB of memory, and 8 or 15 seconds for a picture | The limits hold what a hostile file can take from the computer (D850). They are also why a picture's file ends at 256 MB |
| No decoded or decrypted media on the disk unencrypted | D841. Saving or opening a file is the user's own act |
| The homeserver's small copy of a picture, 8 MB at most | One that is larger is no small copy, and a fault or a trick of the server (D1202) |
| Links out of an SVG, and its own fonts | Both would have the process reach something outside the file ([D930](../architecture.md#decision-records)) |
| The databases are encrypted | There is no way back that leaves nothing readable on the disk, and it costs little ([D630](../architecture.md#decision-records)) |
| Nothing on the wire names kyubi | A client that few people use is a mark of its own ([D23](../architecture.md#decision-records)) |
| Tor and a proxy never fall back to a direct connection | [D6](../architecture.md#decision-records) |
| Nothing reaches the accounts of two profiles, and one gesture's requests for several accounts are spread | It is the one promise a profile makes ([D134](../architecture.md#decision-records)); within a profile, [D332](../architecture.md#decision-records) |
| Messages sent before the session began do not notify | Without it, every login would announce old messages. The inbox lists them ([D65](../architecture.md#decision-records)) |
| A log quotes no error and no name | [D771](../architecture.md#decision-records) |
