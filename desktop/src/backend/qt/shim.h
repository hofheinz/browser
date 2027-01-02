// The functions between Rust and Qt. `mod.rs` mirrors every declaration in this file.
//
// This layer only translates. It knows nothing about commands, rules or settings, and it decides
// nothing: whatever has to be decided is asked through `Callbacks`.
#pragma once
#include <cstddef>
#include <cstdint>

extern "C" {

// UTF-8, not terminated. Valid only during the call.
struct Text {
    const char *at;
    size_t size;
};

// Receives results. `to` is whatever was passed along with it.
using Sink = void (*)(void *to, Text text);

// What `Callbacks::event` reports. `id` belongs to a window, a view, a question or a download.
enum EventKind : int32_t {
    EventWake = 0,
    EventTimer,         // id: timer
    EventWindowClose,   // id: window
    EventWindowResized, // id: window, a: width
    EventWindowActive,  // id: window
    EventBarClick,      // id: window, a: area | line << 8 | button << 16 | modifiers << 24, b: x
    EventInput,         // id: window, s: text
    EventPaste,         // id: window, a: bytes before the cursor, s: text
    EventStarted = 20,  // id: view (also for all up to EventFound)
    EventProgress,      // a: percent
    EventFinished,      // a: success
    EventFailed,        // a: domain, b: code, s: description, t: URL
    EventUrl,           // s: URL
    EventTitle,         // s: title
    EventHover,         // s: URL
    EventScroll,        // a: percent, or -1 if there is nothing to scroll
    EventAudible,       // a: yes or no
    EventCrashed,       // a: reason, b: exit code
    EventFullscreen,    // a: on or off
    EventCloseView,
    EventPrint,
    EventConsole,       // a: level, s: text, t: source
    EventFound,         // a: number of the match, b: how many
    EventReply = 50,    // id: of the script, a: frame, s: JSON
    EventDialog,        // id: question, a: view, b: DialogKind, s: text, t: origin, newline, default
    EventPermission,    // id: question, a: view, b: kind, s: origin
    EventCertificate,   // id: question, a: view, b: 1 overridable | 2 page itself, s: URL, t: text
    EventFiles,         // id: question, a: view, b: mode, s: accepted types, one per line
    EventLogin,         // id: question, a: view, b: whether for a proxy, s: URL or proxy, t: realm
    EventDownload,      // id: download, a: view, b: size or -1, s: URL, t: suggested name
    EventDownloadChanged, // id: download, a: state, b: bytes received, s: reason
    EventCleared,       // id: as given to br_clear or br_cookies_load, a: success
    EventPrinted,       // id: view, a: success, s: path
};

enum DialogKind : int32_t { DialogAlert, DialogConfirm, DialogPrompt };

struct Request {
    int32_t kind;       // QWebEngineUrlRequestInfo::ResourceType
    int32_t navigation; // QWebEngineUrlRequestInfo::NavigationType
    Text method;
    Text url;
    Text page;          // URL of the page in the tab
    Text initiator;     // origin of the document that asks
};

// `request` and `cookie` can be called from any thread.
struct Callbacks {
    void (*ready)();
    void (*event)(int32_t kind, uint64_t id, int64_t a, int64_t b, Text s, Text t);
    // Whether the key was used and must not reach the page.
    bool (*key)(uint32_t window, int32_t key, uint32_t modifiers, Text text);
    // 0: allow, 1: block, 2: go to the URL given to the sink instead.
    int32_t (*request)(const Request *, void *to, Sink);
    bool (*cookie)(uint32_t profile, Text page, Text origin, bool third_party);
    // A request for an address with the scheme of `Setup`. The answer is its type, a line break, and
    // the content.
    void (*ask)(uint32_t profile, Text initiator, Text url, Text message, void *to, Sink);
    // A page of the browser itself, as HTML.
    void (*internal)(Text url, void *to, Sink);
    bool (*navigate)(uint32_t view, Text url, int32_t navigation, bool main_frame, bool user);
    // ID of the view that shall show a new window of a page, or 0.
    uint32_t (*open)(uint32_t view, Text url, int32_t target, bool user);
};

struct Setup {
    Text scheme;     // for `ask`; a random name
    Text storage;    // directories
    Text cache;
    Text user_agent; // empty: the one of the engine, without the name of this program
    Text languages;
};

int32_t br_run(Text name, const Setup *, const Callbacks *);
void br_quit(int32_t code);
void br_wake(); // from any thread
void br_timer(uint64_t id, int32_t milliseconds);
void br_versions(void *to, Sink); // engine, Chromium, security patches, Qt; one per line
void br_clipboard(bool primary, void *to, Sink);
void br_set_clipboard(bool primary, Text);

// For all pages, by name: see `attributes` in shim.cpp. False if the engine does not know it.
bool br_attribute(Text name, bool on);
void br_engine_font(Text which, Text family);
void br_engine_font_size(Text which, int32_t pixels);
void br_spelling(Text languages); // separated by spaces; empty: off

// Windows. An area is a stack of text lines.
enum AreaId : uint8_t { AreaTop, AreaBottom, AreaOver };
struct Item {
    int32_t line, x, width;
    Text text;
    uint32_t foreground, background; // ARGB; a transparent background is not painted
    uint8_t bold, elide, align;      // elide: end, start; align: left, centre, right
};
int32_t br_font(Text families, double points, int32_t pixels); // one size is 0; height of a line
int32_t br_measure(Text, bool bold);
bool br_is_dark();
void br_window_open(uint32_t window, uint32_t background);
void br_window_close(uint32_t window);
void br_window_title(uint32_t window, Text);
void br_window_fullscreen(uint32_t window, bool on);
void br_window_activate(uint32_t window);
int32_t br_window_width(uint32_t window);
void br_draw(uint32_t window, uint8_t area, int32_t lines, int32_t height, uint32_t background, bool atTop, const Item *, size_t);
void br_input_show(uint32_t window, uint8_t area, int32_t line, int32_t x, int32_t width, bool secret, uint32_t foreground, uint32_t background);
void br_input_set(uint32_t window, Text text, int32_t cursor, int32_t selected);
void br_input_cursor(uint32_t window, uint8_t shape, int32_t width, int32_t blink, uint32_t colour);
void br_input_insert(uint32_t window, Text text, void *to, Sink);
int64_t br_input_at(uint32_t window);
bool br_input_edit(uint32_t window, Text action, bool select, bool spaces, void *to, Sink);
void br_input_hide(uint32_t window);

// Views. Profile 0 is the normal one; all others are never written to the disk.
struct Script {
    Text code;
    uint32_t world;
};
void br_scripts(uint32_t profile, const Script *, size_t);
void br_view_open(uint32_t view, uint32_t window, uint32_t profile);
void br_view_move(uint32_t view, uint32_t window);
void br_view_close(uint32_t view);
void br_view_show(uint32_t window, uint32_t view);
void br_view_focus(uint32_t view);
void br_load(uint32_t view, Text url);
void br_html(uint32_t view, Text html, Text url);
void br_go(uint32_t view, int32_t steps);
void br_reload(uint32_t view, bool everything);
void br_stop(uint32_t view);
void br_history(uint32_t view, void *to, Sink); // first line: index; then URL, tab, title
void br_page(uint32_t view, bool javascript, bool images, bool autoplay, bool force_dark);
void br_zoom(uint32_t view, double factor);
void br_background(uint32_t view, uint32_t colour);
void br_mute(uint32_t view, bool on);
size_t br_frames(uint32_t view); // takes a new list of the frames; 0 is the page itself
void br_frame_url(uint32_t view, size_t frame, void *to, Sink);
// The number of the frame around it, or which one it is there.
size_t br_frame_place(uint32_t view, size_t frame, bool parent);
void br_script(uint32_t view, size_t frame, uint32_t world, Text code, uint64_t reply);
void br_find(uint32_t view, Text text, bool backward, bool exact);
void br_click(uint32_t view, double x, double y); // in CSS pixels
void br_hover(uint32_t view, double x, double y);
void br_press(uint32_t view, int32_t key, uint32_t modifiers, Text text);
void br_edit(uint32_t view, Text action); // copy, cut, paste, undo, redo, select-all
void br_save(uint32_t view, Text path, int32_t format); // 0: HTML only, 1: with files, 2: MHTML
void br_print(uint32_t view, Text path);
void br_fetch(uint32_t view, Text url, Text name); // as a download
void br_inspect(uint32_t view, uint32_t tools);

// Answers to questions. `text` is used by prompts, logins (user, newline, password) and files.
void br_answer(uint64_t question, bool yes, Text text);
void br_download(uint64_t download, Text path); // empty path: cancel

// Data of sites.
void br_cookies(uint32_t profile, void *to, Sink); // domain, tab, path, tab, name; one per line
void br_cookie_delete(uint32_t profile, Text domain, Text path, Text name);
void br_clear(uint32_t profile, Text origins, uint64_t id); // one per line
void br_cookies_load(uint32_t profile, uint64_t id);
void br_clear_cache(uint32_t profile);
void br_clear_visited(uint32_t profile);
}
