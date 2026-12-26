/**
 * Kusanagi Theme Manager
 * Handles switching and persistence of UI themes
 */

const ThemeManager = {
    themes: {
        section9pro: {
            name: 'Section 9 Pro',
            class: 'theme-section9-pro',
            icon: '🏛️',
            mode: 'light',
            themeColor: '#F3EEE7'
        },
        cyberpunk: {
            name: 'Cyberpunk',
            class: 'theme-cyberpunk',
            icon: '⚡',
            mode: 'dark',
            themeColor: '#0a0f1e'
        },
        modern: {
            name: 'Modern 2026',
            class: 'theme-modern',
            icon: '✨',
            mode: 'dark',
            themeColor: '#0f172a'
        },
        lootdrop: {
            name: 'Loot-Drop',
            class: 'theme-loot-drop',
            icon: '💎',
            mode: 'dark',
            themeColor: '#0b0e14'
        },
        fundy: {
            name: 'Fundy Swiss',
            class: 'theme-fundy',
            icon: '🇨🇭',
            mode: 'dark',
            themeColor: '#05070a'
        },
        white: {
            name: 'Pristine White',
            class: 'theme-white',
            icon: '⚪',
            mode: 'light',
            themeColor: '#ffffff'
        },
        apple: {
            name: 'Apple Style',
            class: 'theme-apple',
            icon: '🍎',
            mode: 'light',
            themeColor: '#ffffff'
        },
        notebook: {
            name: 'Notebook',
            class: 'theme-notebook',
            icon: '📒',
            mode: 'light',
            themeColor: '#fffdf7'
        }
    },

    defaultTheme: 'section9pro',
    storageKey: 'kusanagi_active_theme',
    prevDarkThemeKey: 'kusanagi_prev_dark_theme',
    prevLightThemeKey: 'kusanagi_prev_light_theme',

    getActiveThemeKey() {
        const saved = localStorage.getItem(this.storageKey);
        return saved && this.themes[saved] ? saved : this.defaultTheme;
    },

    init() {
        this.applyTheme(this.getActiveThemeKey());
        this.renderSwitcher();
        this.renderModeSwitch();
    },

    toggleMode() {
        const currentKey = this.getActiveThemeKey();
        const currentTheme = this.themes[currentKey];
        if (currentTheme.mode === 'light') {
            localStorage.setItem(this.prevLightThemeKey, currentKey);
            const prevDark = localStorage.getItem(this.prevDarkThemeKey);
            this.setTheme(prevDark && this.themes[prevDark] ? prevDark : 'modern');
        } else {
            localStorage.setItem(this.prevDarkThemeKey, currentKey);
            const prevLight = localStorage.getItem(this.prevLightThemeKey);
            this.setTheme(prevLight && this.themes[prevLight] ? prevLight : 'section9pro');
        }
    },

    renderModeSwitch() {
        const container = document.getElementById('theme-mode-switch-container');
        if (!container) return;

        const currentTheme = this.themes[this.getActiveThemeKey()];
        const isLight = currentTheme.mode === 'light';

        container.innerHTML = `
            <button class="cyber-btn mode-toggle-btn" onclick="ThemeManager.toggleMode()" 
                    title="${isLight ? 'Switch to Dark Mode' : 'Switch to Light Mode (Section 9 Pro)'}"
                    style="width: 40px; height: 40px; border-radius: 50%; padding: 0; display: flex; align-items: center; justify-content: center;">
                ${isLight ? '🌙' : '☀️'}
            </button>
        `;
    },

    setTheme(themeName) {
        if (!this.themes[themeName]) return;
        localStorage.setItem(this.storageKey, themeName);
        this.applyTheme(themeName);
        this.renderSwitcher();
        this.renderModeSwitch();
    },

    applyTheme(themeName) {
        const key = this.themes[themeName] ? themeName : this.defaultTheme;
        const theme = this.themes[key];

        // Remove all theme classes from body
        Object.values(this.themes).forEach(t => {
            document.body.classList.remove(t.class);
        });

        // Add active theme class
        document.body.classList.add(theme.class);

        // Update root attributes & browser chrome theme-color
        document.documentElement.setAttribute('data-theme-name', key);
        document.documentElement.setAttribute('data-theme', theme.mode);
        const metaThemeColor = document.querySelector('meta[name="theme-color"]');
        if (metaThemeColor && theme.themeColor) {
            metaThemeColor.setAttribute('content', theme.themeColor);
        }

        // Update switcher UI if it exists
        const display = document.getElementById('active-theme-name');
        if (display) display.textContent = theme.name;

        // Notify theme-aware charts and widgets
        window.dispatchEvent(new CustomEvent('kusanagi:theme-changed', {
            detail: { key, mode: theme.mode }
        }));
    },

    renderSwitcher() {
        const container = document.getElementById('theme-switcher-container');
        if (!container) return;

        const activeTheme = this.getActiveThemeKey();

        container.innerHTML = `
            <div class="theme-dropdown">
                <button class="cyber-btn theme-btn" onclick="ThemeManager.toggleMenu()">
                    <span id="active-theme-icon">${this.themes[activeTheme].icon}</span>
                    <span id="active-theme-name">${this.themes[activeTheme].name}</span>
                    <span class="chevron">▼</span>
                </button>
                <div id="theme-menu" class="theme-menu" style="display: none;">
                    ${Object.entries(this.themes).map(([key, theme]) => `
                        <div class="theme-option ${key === activeTheme ? 'active' : ''}" 
                             onclick="ThemeManager.setTheme('${key}'); ThemeManager.toggleMenu();">
                            <span class="option-icon">${theme.icon}</span>
                            <span class="option-name">${theme.name}</span>
                        </div>
                    `).join('')}
                </div>
            </div>
        `;
    },

    toggleMenu() {
        const menu = document.getElementById('theme-menu');
        if (menu) {
            menu.style.display = menu.style.display === 'none' ? 'block' : 'none';
        }
    }
};

// Handle clicks outside the menu
document.addEventListener('click', (e) => {
    const menu = document.getElementById('theme-menu');
    const btn = document.querySelector('.theme-btn');
    if (menu && btn && !menu.contains(e.target) && !btn.contains(e.target)) {
        menu.style.display = 'none';
    }
});

// Auto-init on script load
if (typeof document !== 'undefined') {
    document.addEventListener('DOMContentLoaded', () => ThemeManager.init());
}

window.ThemeManager = ThemeManager;
