import { apiRequest, bodyOrStatus } from './api.js';

export const logTypes = [
    { id: 'members', icon: '👥', label: 'Members' },
    { id: 'dj', icon: '🎧', label: 'DJ' },
    { id: 'messages', icon: '💬', label: 'Messages' },
];

const memberEmoji = { joined: '➕', left: '➖', moved: '↔️' };
const djEmoji = { track: '🎵', tts_message: '📡', noise: '🔊', stopped: '⏹️', skip: '⏭️' };
const messageEmoji = '💬';

export function logs() {
    return {
        logTypes,
        logLimit: 50,
        logResult: null,
        logLoading: false,
        logError: '',

        async loadLogs(offset = null, direction = 'backward') {
            const { name: guildId, logType } = this.route;
            const limit = Math.min(500, Math.max(10, Number.parseInt(this.logLimit, 10) || 50));
            this.logLimit = limit;
            const params = new URLSearchParams({ limit, direction });
            if (offset !== null) {
                params.set('offset', offset);
            }
            this.logLoading = true;
            this.logError = '';
            try {
                const response = await apiRequest(`/api/guilds/${guildId}/logs/${logType}?${params}`, {
                    errorMessage: bodyOrStatus,
                });
                const result = await response.json();
                if (this.route.name === guildId && this.route.logType === logType) {
                    this.logResult = result;
                }
            } catch (e) {
                this.logResult = null;
                this.logError = `Error loading logs: ${e.message}`;
                console.error('Error loading logs:', e);
            } finally {
                this.logLoading = false;
            }
        },

        loadLatestLogs() {
            return this.loadLogs();
        },

        loadPreviousLogs() {
            if (this.logResult?.has_previous) {
                this.loadLogs(this.logResult.start_offset, 'backward');
            }
        },

        loadNextLogs() {
            if (this.logResult?.has_next) {
                this.loadLogs(this.logResult.end_offset, 'forward');
            }
        },

        logTime(content) {
            return new Date(content.timestamp).toLocaleString();
        },

        logIcon(content) {
            const emoji = {
                dj: djEmoji[content.event_type],
                members: memberEmoji[content.action],
                messages: messageEmoji,
            }[this.route.logType];
            return emoji || '•';
        },

        logTitle(content) {
            const titles = {
                dj: () => this.djLogTitle(content),
                members: () => this.memberLogTitle(content),
                messages: () => this.messageLogTitle(content),
            };
            return titles[this.route.logType]();
        },

        logDetail(content) {
            const details = {
                dj: () => this.djLogDetail(content),
                members: () => this.memberLogDetail(content),
                messages: () => this.messageLogDetail(content),
            };
            return details[this.route.logType]();
        },

        messageLogTitle(content) {
            const channel = content.channel_name ? `#${content.channel_name}` : 'unknown channel';
            const thread = content.thread_name ? ` / ${content.thread_name}` : '';
            return `${content.author} in ${channel}${thread}`;
        },

        messageLogDetail(content) {
            const roles = content.roles.map((role) => role.name ?? role.id).join(', ');
            return `Roles: ${roles || 'none'} | ${content.content}`;
        },

        memberLogTitle(content) {
            const nickname = content.nickname ? ` (${content.nickname})` : '';
            return `${content.username}${nickname} ${content.action}`;
        },

        memberLogDetail(content) {
            const channel = content.channel_id ? ` | Channel ID: ${content.channel_id}` : '';
            return `User ID: ${content.user_id}${channel}`;
        },

        djLogTitle(content) {
            const label = content.event_type.replace(/_/g, ' ');
            return `${label.charAt(0).toUpperCase()}${label.slice(1)}`;
        },

        djLogDetail(content) {
            const details = content.details;
            const parts = [];
            if (details.schedule) {
                parts.push(`Schedule: ${details.schedule}`);
            }
            if (details.rrule) {
                parts.push(`Rule: ${details.rrule}`);
            }
            if (details.command) {
                parts.push(`Command: ${details.command}`);
            }
            if (details.error) {
                parts.push(`Error: ${details.error}`);
            }
            if (details.filename) {
                parts.push(`Track: ${details.filename} (${details.duration_secs}s)`);
            } else if (details.message) {
                parts.push(`Message: "${details.message}" (${details.target_loops} loops)`);
            } else if (details.duration_secs) {
                parts.push(`Duration: ${details.duration_secs}s`);
            }
            if (details.playlist) {
                const progress = details.playlist_total
                    ? ` (${details.playlist_played}/${details.playlist_total})`
                    : '';
                parts.push(`Playlist: ${details.playlist}${progress}`);
            }
            if (details.requested) {
                parts.push('Requested');
            }
            if (details.signal_preset) {
                parts.push(`Preset: ${details.signal_preset}`);
            }
            if (details.channel_status) {
                parts.push(`Status: ${details.channel_status}`);
            }
            if (details.announcement) {
                parts.push(`Announcement: "${details.announcement}"`);
            }
            return parts.join(' | ');
        },
    };
}
