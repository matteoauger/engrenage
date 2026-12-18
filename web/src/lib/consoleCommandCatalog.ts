export interface ConsoleCommandDefinition {
    name: string
    syntax: string
    description: string
}

/** Current top-level commands and syntax from the server's `/help` output. */
export const CONSOLE_COMMANDS: readonly ConsoleCommandDefinition[] = [
    {
        name: 'activate',
        syntax: '/activate <position> [argument object]',
        description: 'Runs activate on targeted block with supplied arguments.',
    },
    {
        name: 'announce',
        syntax: '/announce <announcement message> [range]',
        description:
            'Announce a server wide message in all groups. If range is set, then it will only send this message to players in this block range.',
    },
    {
        name: 'announcenear',
        syntax: '/announcenear [range] <announcement message>',
        description:
            'Announce a server wide message in all groups. Only sends this message to players in given block range.',
    },
    {
        name: 'autosavenow',
        syntax: '/autosavenow',
        description: 'Save the world immediately.',
    },
    {
        name: 'ban',
        syntax: '/ban <player name> <duration> <reason>',
        description: 'Ban a player from the server.',
    },
    {
        name: 'bir',
        syntax: '/bir',
        description: 'Block id remapper info and fixing tool.',
    },
    {
        name: 'bre',
        syntax: '/bre',
        description: 'Player owned Block reinforcement privilege management.',
    },
    {
        name: 'chbr',
        syntax: '/chbr',
        description: 'Reload command handbook texts.',
    },
    {
        name: 'chunk',
        syntax: '/chunk',
        description: 'Commands affecting chunks.',
    },
    {
        name: 'clearinv',
        syntax: '/clearinv',
        description: 'Empties your inventory.',
    },
    { name: 'db', syntax: '/db', description: 'Save-game related commands.' },
    {
        name: 'debug',
        syntax: '/debug',
        description: 'Debug and Developer utilities.',
    },
    { name: 'dev', syntax: '/dev', description: 'Gamedev tools.' },
    {
        name: 'dweather',
        syntax: '/dweather',
        description: 'Show the current rift activity.',
    },
    {
        name: 'e',
        syntax: '/e',
        description: 'Entity control via entity selector.',
    },
    {
        name: 'eir',
        syntax: '/eir',
        description: 'Entity code remapper info and fixing tool.',
    },
    {
        name: 'emote',
        syntax: '/emote [emote]',
        description: 'Execute an emote on your player.',
    },
    {
        name: 'entity',
        syntax: '/entity',
        description: 'Entity control via entity selector.',
    },
    {
        name: 'errorreporter',
        syntax: '/errorreporter <activate>',
        description: 'Toggles on/off the error reporting dialog on startup.',
    },
    {
        name: 'executeas',
        syntax: '/executeas <caller> <command without />',
        description:
            'Execute a command as a selected player/entity, using that caller’s privileges.',
    },
    {
        name: 'fixmapping',
        syntax: '/fixmapping',
        description: 'Fix collectible mapping issues.',
    },
    {
        name: 'gamemode',
        syntax: '/gamemode [playername] [mode]',
        description:
            'Get or set one player’s game mode. Omit playername to get or set your own.',
    },
    {
        name: 'gbre',
        syntax: '/gbre',
        description: 'Group owned Block reinforcement privilege management.',
    },
    {
        name: 'genbackup',
        syntax: '/genbackup [filename]',
        description:
            'Creates a copy of the current save game in the Backups folder.',
    },
    {
        name: 'giveblock',
        syntax: '/giveblock <block code> [quantity] [target] [attributes]',
        description: 'Give blocks to a target.',
    },
    {
        name: 'giveitem',
        syntax: '/giveitem <item code> [quantity] [target] [attributes]',
        description: 'Give items to a target.',
    },
    {
        name: 'gm',
        syntax: '/gm [playername] [mode]',
        description: 'Shorthand for /gamemode.',
    },
    { name: 'group', syntax: '/group', description: 'Manage a player group.' },
    {
        name: 'groupinvite',
        syntax: '/groupinvite <enable>',
        description: 'Enables or disables group invites to be sent to you.',
    },
    {
        name: 'hardban',
        syntax: '/hardban <player name>',
        description: 'Ban a player forever without reason.',
    },
    {
        name: 'hardstop',
        syntax: '/hardstop',
        description: 'Immediately stop the server.',
    },
    {
        name: 'help',
        syntax: '/help [commandname] [subcommand] [subsubcommand]',
        description:
            'Display the list of available server commands or command help.',
    },
    {
        name: 'iir',
        syntax: '/iir',
        description: 'Item id remapper info and fixing tool.',
    },
    { name: 'info', syntax: '/info', description: 'Server information.' },
    {
        name: 'ipblock',
        syntax: '/ipblock',
        description: 'Manage the temporary IP block list.',
    },
    {
        name: 'kick',
        syntax: '/kick <player name> [kick reason]',
        description: 'Kicks a player from the server.',
    },
    { name: 'kill', syntax: '/kill', description: 'Kill yourself.' },
    { name: 'land', syntax: '/land', description: 'Manage land rights.' },
    {
        name: 'list',
        syntax: '/list',
        description:
            'Show global lists (clients, banned, roles or privileges).',
    },
    {
        name: 'macro',
        syntax: '/macro',
        description: 'Manage server side macros.',
    },
    {
        name: 'moddb',
        syntax: '/moddb',
        description: 'ModDB utility. To install and remove mods.',
    },
    { name: 'mystats', syntax: '/mystats', description: 'Show player stats.' },
    {
        name: 'nexttempstorm',
        syntax: '/nexttempstorm',
        description: 'Tells you the amount of days until the next storm.',
    },
    { name: 'npc', syntax: '/npc', description: 'NPC commands.' },
    { name: 'npcs', syntax: '/npcs', description: 'NPC control.' },
    {
        name: 'op',
        syntax: '/op <playername>',
        description: 'Give a player admin status.',
    },
    {
        name: 'player',
        syntax: '/player <player>',
        description: 'Player control.',
    },
    {
        name: 'role',
        syntax: '/role <rolename>',
        description: 'Modify or see player role related data.',
    },
    {
        name: 'sc',
        syntax: '/sc',
        description: 'Read or set server configuration.',
    },
    {
        name: 'self',
        syntax: '/self',
        description: 'Information about your player.',
    },
    {
        name: 'serverconfig',
        syntax: '/serverconfig',
        description: 'Read or set server configuration.',
    },
    {
        name: 'setambient',
        syntax: '/setambient <json_code>',
        description:
            'Sets the server controlled ambient for everyone. Json format.',
    },
    {
        name: 'setblock',
        syntax: '/setblock <block code> <target>',
        description: 'Set a block at a given location.',
    },
    {
        name: 'setstorystrucpos',
        syntax: '/setstorystrucpos <code> <position> [confirm]',
        description: 'Set the location of a story structure.',
    },
    {
        name: 'settlpos',
        syntax: '/settlpos <translocator position> <target position> [relative]',
        description:
            'Set the target teleport position of the currently looked-at translocator.',
    },
    {
        name: 'stats',
        syntax: '/stats [compact]',
        description: 'Show server statistics.',
    },
    {
        name: 'stop',
        syntax: '/stop [exit code]',
        description: 'Stop the server.',
    },
    {
        name: 'time',
        syntax: '/time',
        description: 'Get or set world time or time speed.',
    },
    {
        name: 'timeswitch',
        syntax: '/timeswitch',
        description: 'Timeswitch and dimensions switching commands.',
    },
    {
        name: 'tp',
        syntax: '/tp <source> <target>',
        description:
            'Teleport a player or entity to a location or another player.',
    },
    {
        name: 'tpstoryloc',
        syntax: '/tpstoryloc <resonancearchive/lazaret/village/devastationarea/tobiascave/treasurehunter>',
        description: 'Teleport to a story structure instance.',
    },
    {
        name: 'tpwp',
        syntax: '/tpwp <name>',
        description:
            'Teleport yourself to a waypoint starting with the supplied name.',
    },
    {
        name: 'unban',
        syntax: '/unban <player name>',
        description: 'Remove a player ban.',
    },
    {
        name: 'upnp',
        syntax: '/upnp [on_off]',
        description: 'Runtime-only setting for automatic port forwarding.',
    },
    {
        name: 'waypoint',
        syntax: '/waypoint',
        description:
            'Put a waypoint at this location, visible to you on the map.',
    },
    {
        name: 'wc',
        syntax: '/wc [key] [value]',
        description: 'Modify the world config.',
    },
    {
        name: 'wcc',
        syntax: '/wcc <bool/double/float/int/string> <key> <value>',
        description: 'Add a new world config value.',
    },
    {
        name: 'we',
        syntax: '/we',
        description: 'Creative mode world editing tools.',
    },
    {
        name: 'weather',
        syntax: '/weather',
        description: 'Show or set current weather info.',
    },
    { name: 'wgen', syntax: '/wgen', description: 'World generator tools.' },
    {
        name: 'whenwillitstopraining',
        syntax: '/whenwillitstopraining',
        description: 'When does it finally stop to rain around here?!',
    },
    {
        name: 'whitelist',
        syntax: '/whitelist',
        description: 'Whitelist control.',
    },
    {
        name: 'worldconfig',
        syntax: '/worldconfig [key] [value]',
        description: 'Modify the world config.',
    },
    {
        name: 'worldconfigcreate',
        syntax: '/worldconfigcreate <bool/double/float/int/string> <key> <value>',
        description: 'Create a new world config value.',
    },
] as const
