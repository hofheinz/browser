// See shim.h.
#include "shim.h"

#include <QApplication>
#include <QAuthenticator>
#include <QBasicTimer>
#include <QBuffer>
#include <QClipboard>
#include <QEventLoop>
#include <QFileInfo>
#include <QFontInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QJsonValue>
#include <QKeyEvent>
#include <QLineEdit>
#include <QMouseEvent>
#include <QNetworkCookie>
#include <QPainter>
#include <QPointer>
#include <QProxyStyle>
#include <QRegularExpression>
#include <QStyleHints>
#include <QTextBoundaryFinder>
#include <QTimer>
#include <QWebEngineCertificateError>
#include <QWebEngineClientCertificateSelection>
#include <QWebEngineCookieStore>
#include <QWebEngineDownloadRequest>
#include <QWebEngineFileSystemAccessRequest>
#include <QWebEngineFindTextResult>
#include <QWebEngineFrame>
#include <QWebEngineFullScreenRequest>
#include <QWebEngineHistory>
#include <QWebEngineLoadingInfo>
#include <QWebEngineNavigationRequest>
#include <QWebEngineNewWindowRequest>
#include <QWebEnginePage>
#include <QWebEnginePermission>
#include <QWebEngineProfile>
#include <QWebEngineRegisterProtocolHandlerRequest>
#include <QWebEngineScript>
#include <QWebEngineScriptCollection>
#include <QWebEngineSettings>
#include <QWebEngineUrlRequestInfo>
#include <QWebEngineUrlRequestInterceptor>
#include <QWebEngineUrlRequestJob>
#include <QWebEngineUrlScheme>
#include <QWebEngineUrlSchemeHandler>
#include <QWebEngineView>
#include <QWheelEvent>
#include <QWindow>
#include <QtWebEngineCoreVersion>

#include <map>
#include <memory>
#include <set>
#include <unordered_map>
#include <vector>

namespace {

QString string(Text t) { return QString::fromUtf8(t.at, qsizetype(t.size)); }
QByteArray bytes(Text t) { return QByteArray(t.at, qsizetype(t.size)); }
QUrl url(Text t) { return QUrl(string(t)); }
Text text(const QByteArray &b) { return {b.constData(), size_t(b.size())}; }
QByteArray utf8(const QUrl &u) { return u.toEncoded(); }
QByteArray utf8(const QString &s) { return s.toUtf8(); } // would otherwise become a QUrl

Callbacks call;
QByteArray askScheme;
// What filters put in the place of something else (`RESOURCES` in guard.rs).
constexpr char resourceScheme[] = "browser-resource";
QByteArray storagePath, cachePath, userAgent, languages;
QFont barFont;

void emitEvent(EventKind kind, uint64_t id, int64_t a = 0, int64_t b = 0, const QByteArray &s = {}, const QByteArray &t = {}) {
    call.event(kind, id, a, b, text(s), text(t));
}

// Collects what Rust gives to a sink.
QByteArray collected(const std::function<void(void *, Sink)> &f) {
    QByteArray result;
    f(&result, [](void *to, Text t) { static_cast<QByteArray *>(to)->append(t.at, qsizetype(t.size)); });
    return result;
}

// ---- Questions ----

// Some questions have to be answered before a function returns. They wait in a loop of their own.
struct Question {
    uint32_t view = 0;
    std::function<void(bool, const QString &)> answer;
};
std::map<uint64_t, Question> questions;
uint64_t lastQuestion = 0;

uint64_t ask(uint32_t view, std::function<void(bool, const QString &)> answer) {
    questions[++lastQuestion] = {view, std::move(answer)};
    return lastQuestion;
}

bool askAndWait(uint32_t view, QString &result, const std::function<void(uint64_t)> &announce) {
    QEventLoop loop;
    bool yes = false;
    const uint64_t id = ask(view, [&](bool y, const QString &t) {
        yes = y;
        if (y) result = t;
        loop.quit();
    });
    announce(id);
    if (questions.count(id)) loop.exec();
    return yes;
}

// ---- Bars ----

struct Piece {
    int line, x, width;
    QString text;
    QColor foreground, background;
    bool bold;
    int elide, align;
};

uint32_t modifierBits(Qt::KeyboardModifiers m) {
    return (m & Qt::ShiftModifier ? 1 : 0) | (m & Qt::ControlModifier ? 2 : 0) | (m & Qt::AltModifier ? 4 : 0) | (m & Qt::MetaModifier ? 8 : 0);
}

Qt::KeyboardModifiers modifiers(uint32_t bits) {
    Qt::KeyboardModifiers m;
    if (bits & 1) m |= Qt::ShiftModifier;
    if (bits & 2) m |= Qt::ControlModifier;
    if (bits & 4) m |= Qt::AltModifier;
    if (bits & 8) m |= Qt::MetaModifier;
    return m;
}

class Bar : public QWidget {
public:
    Bar(QWidget *parent, uint32_t window, uint8_t area) : QWidget(parent), window(window), area(area) {
        setAttribute(Qt::WA_OpaquePaintEvent);
        setFocusPolicy(Qt::NoFocus);
        hide();
    }
    uint32_t window;
    uint8_t area;
    int lines = 0, lineHeight = 1;
    QColor background;
    QList<Piece> pieces;

protected:
    void paintEvent(QPaintEvent *) override {
        QPainter p(this);
        p.fillRect(rect(), background);
        QFont bold = barFont;
        bold.setBold(true);
        for (const Piece &i : pieces) {
            const QRect r(i.x, i.line * lineHeight, i.width, lineHeight);
            if (i.background.alpha()) p.fillRect(r, i.background);
            p.setFont(i.bold ? bold : barFont);
            p.setPen(i.foreground);
            static const Qt::TextElideMode modes[] = {Qt::ElideRight, Qt::ElideLeft};
            static const Qt::Alignment sides[] = {Qt::AlignLeft, Qt::AlignHCenter, Qt::AlignRight};
            const QString shown = p.fontMetrics().elidedText(i.text, modes[i.elide & 1], i.width);
            p.drawText(r, int(sides[qMin(i.align, 2)] | Qt::AlignVCenter) | Qt::TextSingleLine, shown);
        }
    }
    void mousePressEvent(QMouseEvent *e) override {
        const int button = e->button() == Qt::LeftButton ? 1 : e->button() == Qt::MiddleButton ? 2 : e->button() == Qt::RightButton ? 3 : 0;
        if (button) report(button, e->position().toPoint(), e->modifiers());
        e->accept();
    }
    void wheelEvent(QWheelEvent *e) override {
        // Touchpads report small steps.
        turned += e->angleDelta().y() ? e->angleDelta().y() : e->angleDelta().x();
        while (std::abs(turned) >= 120) {
            report(turned > 0 ? 4 : 5, e->position().toPoint(), e->modifiers());
            turned += turned > 0 ? -120 : 120;
        }
        e->accept();
    }

private:
    int turned = 0;
    void report(int button, QPoint at, Qt::KeyboardModifiers m) {
        const int line = at.y() / qMax(1, lineHeight);
        emitEvent(EventBarClick, window, area | line << 8 | button << 16 | int64_t(modifierBits(m)) << 24, at.x());
    }
};

// The cursor of Qt is always a line. This style has none.
class NoCursor : public QProxyStyle {
public:
    int pixelMetric(PixelMetric m, const QStyleOption *o, const QWidget *w) const override { return m == PM_TextCursorWidth ? 0 : QProxyStyle::pixelMetric(m, o, w); }
};

class Input : public QLineEdit {
public:
    Input(QWidget *parent, uint32_t window) : QLineEdit(parent), window(window) {
        // Like pasting, but without any way to look at it first.
        setAcceptDrops(false);
        setFrame(false);
        setContextMenuPolicy(Qt::NoContextMenu);
        auto *s = new NoCursor;
        s->setParent(this);
        setStyle(s);
        QObject::connect(this, &QLineEdit::cursorPositionChanged, this, &Input::light);
        QObject::connect(this, &QLineEdit::textChanged, this, &Input::light);
        hide();
    }

    // Shapes as in `Shape`.
    void setLook(uint8_t newShape, int newThickness, int newBlink, QColor newColour) {
        shape = newShape;
        thickness = newThickness;
        blink = newBlink;
        colour = newColour;
        // Room for the cursor after the last letter.
        setTextMargins(0, 0, shape == 0 ? thickness : fontMetrics().horizontalAdvance(QLatin1Char('0')), 0);
        light();
    }

    // Shows the cursor, which is where somebody is looking right now.
    void light() {
        lit = true;
        blink > 0 && isVisible() ? timer.start(blink, this) : timer.stop();
        update();
    }

    // Where something would be inserted, in bytes.
    qsizetype at() const { return text().left(hasSelectedText() ? selectionStart() : cursorPosition()).toUtf8().size(); }

    void end() {
        // Other than `clear`, this also forgets what could be undone, which can be a password.
        setText({});
        deleted.clear();
        hide();
    }

    // What the command `line` does. Whether there was anything to do.
    bool edit(const QByteArray &what, bool select, bool spaces) {
        const QString before = text();
        const int old = cursorPosition(), size = int(before.size()), from = selectionStart(), to = selectionEnd();
        const bool secret = echoMode() != Normal;
        const auto inWord = [&](int i) { // and nobody gets to know where the words of a password are
            const QChar c = before[i];
            return secret || (spaces ? !c.isSpace() : c.isLetterOrNumber() || c.isMark() || c.isSurrogate());
        };
        const auto word = [&](int step) {
            int i = old;
            for (const bool in : {false, true}) while ((step < 0 ? i > 0 : i < size) && inWord(step < 0 ? i - 1 : i) == in) i += step;
            return i;
        };
        const auto move = [&](int i) {
            const int anchor = from < 0 ? old : from == old ? to : from;
            select ? setSelection(anchor, i - anchor) : setCursorPosition(i);
            if (!select || i == anchor) deselect();
        };
        const auto cut = [&](int i) {
            if (from < 0) setSelection(old, i - old);
            if (hasSelectedText()) {
                if (!secret) deleted = selectedText();
                del();
            }
        };
        if (what == "left") from >= 0 && !select ? move(from) : cursorBackward(select);
        else if (what == "right") from >= 0 && !select ? move(to) : cursorForward(select);
        else if (what == "word-left") move(word(-1));
        else if (what == "word-right") move(word(1));
        else if (what == "start") move(0);
        else if (what == "end") move(size);
        else if (what == "select-all") selectAll();
        else if (what == "delete-left") backspace();
        else if (what == "delete-right") del();
        else if (what == "delete-word-left") cut(word(-1));
        else if (what == "delete-word-right") cut(word(1));
        else if (what == "delete-to-start") cut(0);
        else if (what == "delete-to-end") cut(size);
        else if (what == "delete-all") {
            selectAll();
            if (!secret && size) deleted = before;
            del();
        } else if (what == "copy" || what == "cut") {
            if (secret || from < 0) return false;
            copy();
            if (what == "cut") del();
            return true;
        } else if (what == "paste-deleted") insert(deleted);
        else if (what == "undo") undo();
        else if (what == "redo") redo();
        else if (what == "swap") {
            const int i = qMin(old, size - 1);
            if (i < 1 || before[i].isSurrogate() || before[i - 1].isSurrogate()) return false;
            setSelection(i - 1, 2);
            insert(QString(before[i]) + before[i - 1]);
        }
        light();
        return text() != before || cursorPosition() != old || selectionStart() != from || selectionEnd() != to;
    }

protected:
    // Otherwise, Tab would leave the field.
    bool focusNextPrevChild(bool) override { return true; }
    // Everything else has commands, which keys are bound to.
    void keyPressEvent(QKeyEvent *e) override {
        const QString typed = e->text();
        if (!(e->modifiers() & (Qt::ControlModifier | Qt::AltModifier | Qt::MetaModifier)) && !typed.isEmpty() && typed[0].category() != QChar::Other_Control) insert(typed);
        e->accept();
    }
    // What is pasted can come from a page, so it is not the same as what is typed.
    void mouseReleaseEvent(QMouseEvent *e) override {
        if (e->button() != Qt::MiddleButton) return QLineEdit::mouseReleaseEvent(e);
        if (QGuiApplication::clipboard()->supportsSelection()) {
            deselect();
            emitEvent(EventPaste, window, at(), 0, QGuiApplication::clipboard()->text(QClipboard::Selection).toUtf8());
        }
        e->accept();
    }
    void paintEvent(QPaintEvent *e) override {
        QLineEdit::paintEvent(e);
        if (!lit || !hasFocus()) return;
        // Around the place, as wide as this if the cursor has no width.
        const QRect r = cursorRect();
        const int x = r.x() + r.width() / 2 + 1;
        QPainter p(this);
        if (shape == 0) return p.fillRect(qMax(0, x - thickness / 2), r.y(), thickness, r.height(), colour);
        const QString shown = displayText();
        QTextBoundaryFinder letters(QTextBoundaryFinder::Grapheme, shown);
        letters.setPosition(cursorPosition());
        const qsizetype next = letters.toNextBoundary();
        const QString letter = next < 0 ? QString() : shown.mid(cursorPosition(), next - cursorPosition());
        const int wide = fontMetrics().horizontalAdvance(letter.isEmpty() ? QStringLiteral("0") : letter);
        if (shape == 2) return p.fillRect(x, r.bottom() + 1 - thickness, wide, thickness, colour);
        p.fillRect(x, r.y(), wide, r.height(), colour);
        p.setPen(palette().color(QPalette::Base));
        p.drawText(x, r.y() + fontMetrics().ascent(), letter);
    }
    void timerEvent(QTimerEvent *e) override {
        if (e->timerId() != timer.timerId()) return QLineEdit::timerEvent(e);
        lit = !lit;
        update();
    }
    void showEvent(QShowEvent *e) override {
        QLineEdit::showEvent(e);
        light();
    }
    void hideEvent(QHideEvent *e) override {
        QLineEdit::hideEvent(e);
        timer.stop();
    }

private:
    uint32_t window;
    uint8_t shape = 0;
    int thickness = 1, blink = 0;
    QColor colour;
    bool lit = true;
    QBasicTimer timer;
    // For `paste-deleted`.
    QString deleted;
};

struct View;

class Window : public QWidget {
public:
    explicit Window(uint32_t id) : id(id) {
        for (uint8_t a = 0; a < 3; a++) bars[a] = new Bar(this, id, a);
        input = new Input(bars[AreaOver], id);
        QObject::connect(input, &QLineEdit::textEdited, this, [this](const QString &t) { emitEvent(EventInput, this->id, 0, 0, t.toUtf8()); });
        resize(1100, 800);
        setAutoFillBackground(true);
    }
    uint32_t id;
    Bar *bars[3];
    Input *input;
    QWidget *current = nullptr;
    bool closing = false;
    bool isOverAtTop = false;

    QRect content() const {
        const int top = bars[AreaTop]->isHidden() ? 0 : bars[AreaTop]->height();
        const int bottom = bars[AreaBottom]->isHidden() ? 0 : bars[AreaBottom]->height();
        return {0, top, width(), qMax(0, height() - top - bottom)};
    }
    void arrange() {
        for (Bar *b : bars) b->resize(width(), b->lines * b->lineHeight);
        const QRect r = content();
        bars[AreaTop]->move(0, 0);
        bars[AreaBottom]->move(0, r.bottom() + 1);
        bars[AreaOver]->move(0, isOverAtTop ? r.top() : r.bottom() + 1 - bars[AreaOver]->height());
        if (current) current->setGeometry(r);
        bars[AreaOver]->raise();
    }

protected:
    void resizeEvent(QResizeEvent *) override {
        arrange();
        emitEvent(EventWindowResized, id, width());
    }
    void closeEvent(QCloseEvent *e) override {
        if (closing) return;
        e->ignore();
        emitEvent(EventWindowClose, id);
    }
    void changeEvent(QEvent *e) override {
        if (e->type() == QEvent::ActivationChange && isActiveWindow()) emitEvent(EventWindowActive, id);
        QWidget::changeEvent(e);
    }
};

std::unordered_map<uint32_t, Window *> windows;

// ---- Profiles ----

class Interceptor : public QWebEngineUrlRequestInterceptor {
public:
    explicit Interceptor(QObject *parent) : QWebEngineUrlRequestInterceptor(parent) {}
    void interceptRequest(QWebEngineUrlRequestInfo &info) override {
        const QByteArray method = info.requestMethod(), target = utf8(info.requestUrl()), page = utf8(info.firstPartyUrl()), from = utf8(info.initiator());
        const Request r{info.resourceType(), info.navigationType(), text(method), text(target), text(page), text(from)};
        int32_t answer = 0;
        const QByteArray other = collected([&](void *to, Sink sink) { answer = call.request(&r, to, sink); });
        if (answer == 1) info.block(true);
        if (answer == 2) info.redirect(QUrl::fromEncoded(other));
    }
};

class Answers : public QWebEngineUrlSchemeHandler {
public:
    Answers(QObject *parent, uint32_t profile) : QWebEngineUrlSchemeHandler(parent), profile(profile) {}
    void requestStarted(QWebEngineUrlRequestJob *job) override {
        QUrl url = job->requestUrl();
        const QByteArray scheme = url.scheme().toLatin1();
        const bool ours = scheme == askScheme || scheme == resourceScheme;
        QByteArray answer, type = "text/html; charset=utf-8";
        if (ours) {
            QByteArray message;
            // The address says how long the message is, as it has to be read at once: the engine gives
            // the beginning of a longer one again and again, so that `readAll` would not come to an end.
            const qint64 length = url.query().toLongLong();
            QIODevice *body = job->requestBody();
            if (length > 0 && length <= 1 << 26 && body && (body->isOpen() || body->open(QIODevice::ReadOnly))) {
                message.resize(length);
                if (body->read(message.data(), length) != length) message.clear();
            }
            url.setQuery(QString());
            const QByteArray from = utf8(job->initiator()), target = utf8(url);
            answer = collected([&](void *to, Sink sink) { call.ask(profile, text(from), text(target), text(message), to, sink); });
            const qsizetype end = answer.indexOf('\n');
            if (end <= 0) return job->fail(QWebEngineUrlRequestJob::RequestFailed);
            type = answer.first(end);
            answer.remove(0, end + 1);
            job->setAdditionalResponseHeaders({{"Access-Control-Allow-Origin", "*"}, {"Cache-Control", "no-store"}});
        } else {
            const QByteArray target = utf8(url);
            answer = collected([&](void *to, Sink sink) { call.internal(text(target), to, sink); });
            if (answer.isEmpty()) return job->fail(QWebEngineUrlRequestJob::UrlNotFound);
            job->setAdditionalResponseHeaders({{"Content-Security-Policy", "default-src 'none'; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'"}, {"Cache-Control", "no-store"}});
        }
        auto *buffer = new QBuffer(job);
        buffer->setData(answer);
        buffer->open(QIODevice::ReadOnly);
        job->reply(type, buffer);
    }

private:
    uint32_t profile;
};

struct Profile {
    QWebEngineProfile *engine = nullptr;
    int views = 0;
    QList<QNetworkCookie> cookies;
};
std::map<uint32_t, Profile> profiles;

struct Attribute {
    const char *name;
    QWebEngineSettings::WebAttribute value;
};
constexpr Attribute attributes[] = {
    {"javascript-windows", QWebEngineSettings::JavascriptCanOpenWindows},
    {"clipboard-write", QWebEngineSettings::JavascriptCanAccessClipboard},
    {"clipboard-read", QWebEngineSettings::JavascriptCanPaste},
    {"spatial-navigation", QWebEngineSettings::SpatialNavigationEnabled},
    {"smooth-scrolling", QWebEngineSettings::ScrollAnimatorEnabled},
    {"webgl", QWebEngineSettings::WebGLEnabled},
    {"canvas-acceleration", QWebEngineSettings::Accelerated2dCanvasEnabled},
    {"canvas-reading", QWebEngineSettings::ReadingFromCanvasEnabled},
    {"scrollbars", QWebEngineSettings::ShowScrollBars},
    {"webrtc-public-only", QWebEngineSettings::WebRTCPublicInterfacesOnly},
    {"dns-prefetch", QWebEngineSettings::DnsPrefetchEnabled},
    {"pdf-viewer", QWebEngineSettings::PdfViewerEnabled},
    {"back-forward-cache", QWebEngineSettings::BackForwardCacheEnabled},
    {"print-background", QWebEngineSettings::PrintElementBackgrounds},
    {"print-header", QWebEngineSettings::PrintHeaderAndFooter},
    {"screen-capture", QWebEngineSettings::ScreenCaptureEnabled},
};
std::map<QWebEngineSettings::WebAttribute, bool> chosenAttributes;
std::map<QWebEngineSettings::FontFamily, QString> chosenFonts;
std::map<QWebEngineSettings::FontSize, int> chosenSizes;
QStringList spelling;

void applySettings(QWebEngineProfile *p) {
    QWebEngineSettings *s = p->settings();
    for (auto [a, on] : chosenAttributes) s->setAttribute(a, on);
    for (const auto &[f, family] : chosenFonts) family.isEmpty() ? s->resetFontFamily(f) : s->setFontFamily(f, family);
    for (auto [f, size] : chosenSizes) size <= 0 ? s->resetFontSize(f) : s->setFontSize(f, size);
    p->setSpellCheckLanguages(spelling);
    p->setSpellCheckEnabled(!spelling.isEmpty());
}

void watchDownload(QWebEngineDownloadRequest *d);

Profile &profile(uint32_t id) {
    Profile &p = profiles[id];
    if (p.engine) return p;
    if (id == 0) {
        p.engine = new QWebEngineProfile(QStringLiteral("browser"), qApp);
        p.engine->setPersistentStoragePath(QString::fromUtf8(storagePath));
        p.engine->setCachePath(QString::fromUtf8(cachePath));
        p.engine->setPersistentCookiesPolicy(QWebEngineProfile::AllowPersistentCookies);
    } else {
        p.engine = new QWebEngineProfile(qApp);
    }
    QWebEngineProfile *e = p.engine;
    e->setHttpCacheType(QWebEngineProfile::MemoryHttpCache);
    // The answers of the user are kept as rules for sites, not by the engine.
    e->setPersistentPermissionsPolicy(QWebEngineProfile::PersistentPermissionsPolicy::AskEveryTime);
    e->setPushServiceEnabled(false);
    QString agent = QString::fromUtf8(userAgent);
    if (agent.isEmpty()) agent = e->httpUserAgent().remove(QRegularExpression(QStringLiteral("\\b(QtWebEngine|%1)/\\S* ?").arg(QRegularExpression::escape(QCoreApplication::applicationName()))));
    e->setHttpUserAgent(agent);
    if (!languages.isEmpty()) e->setHttpAcceptLanguage(QString::fromUtf8(languages));
    QWebEngineSettings *s = e->settings();
    s->setAttribute(QWebEngineSettings::ErrorPageEnabled, false);
    s->setAttribute(QWebEngineSettings::FullScreenSupportEnabled, true);
    s->setAttribute(QWebEngineSettings::PluginsEnabled, true); // needed to show PDF
    s->setAttribute(QWebEngineSettings::HyperlinkAuditingEnabled, false);
    s->setAttribute(QWebEngineSettings::AllowRunningInsecureContent, false);
    s->setAttribute(QWebEngineSettings::AllowGeolocationOnInsecureOrigins, false);
    s->setAttribute(QWebEngineSettings::AllowWindowActivationFromJavaScript, false);
    s->setAttribute(QWebEngineSettings::LocalContentCanAccessRemoteUrls, false);
    s->setAttribute(QWebEngineSettings::LocalContentCanAccessFileUrls, false);
    s->setAttribute(QWebEngineSettings::AutoLoadIconsForPage, false);
    s->setAttribute(QWebEngineSettings::FocusOnNavigationEnabled, false);
    s->setAttribute(QWebEngineSettings::NavigateOnDropEnabled, false);
    // Links to other programs arrive as navigations. What happens with them is not for the engine.
    s->setUnknownUrlSchemePolicy(QWebEngineSettings::AllowAllUnknownUrlSchemes);
    applySettings(e);
    e->setUrlRequestInterceptor(new Interceptor(e));
    auto *answers = new Answers(e, id);
    e->installUrlSchemeHandler(askScheme, answers);
    e->installUrlSchemeHandler(resourceScheme, answers);
    e->installUrlSchemeHandler("browser", answers);
    QWebEngineCookieStore *store = e->cookieStore();
    store->setCookieFilter([id](const QWebEngineCookieStore::FilterRequest &r) {
        const QByteArray page = utf8(r.firstPartyUrl), origin = utf8(r.origin);
        return call.cookie(id, text(page), text(origin), r.thirdParty);
    });
    QObject::connect(store, &QWebEngineCookieStore::cookieAdded, e, [id](const QNetworkCookie &c) {
        Profile &p = profiles[id];
        p.cookies.removeIf([&](const QNetworkCookie &o) { return o.hasSameIdentifier(c); });
        p.cookies.append(c);
    });
    QObject::connect(store, &QWebEngineCookieStore::cookieRemoved, e, [id](const QNetworkCookie &c) {
        profiles[id].cookies.removeIf([&](const QNetworkCookie &o) { return o.hasSameIdentifier(c); });
    });
    QObject::connect(e, &QWebEngineProfile::downloadRequested, e, [](QWebEngineDownloadRequest *d) { watchDownload(d); });
    return p;
}

// ---- Views ----

class Page : public QWebEnginePage {
public:
    Page(QWebEngineProfile *p, QObject *parent, uint32_t view) : QWebEnginePage(p, parent), view(view) {}
    uint32_t view;
    // What it is about to show.
    QUrl next;

protected:
    static QByteArray origin(const QUrl &u) { return utf8(u.adjusted(QUrl::RemovePath | QUrl::RemoveQuery | QUrl::RemoveFragment | QUrl::RemoveUserInfo)); }
    bool dialog(DialogKind kind, const QUrl &from, const QString &message, const QString &initial, QString &result) {
        return askAndWait(view, result, [&](uint64_t id) { emitEvent(EventDialog, id, view, kind, message.toUtf8(), origin(from) + '\n' + initial.toUtf8()); });
    }
    void javaScriptAlert(const QUrl &from, const QString &message) override {
        QString ignored;
        dialog(DialogAlert, from, message, {}, ignored);
    }
    bool javaScriptConfirm(const QUrl &from, const QString &message) override {
        QString ignored;
        return dialog(DialogConfirm, from, message, {}, ignored);
    }
    bool javaScriptPrompt(const QUrl &from, const QString &message, const QString &initial, QString *result) override {
        QString typed;
        const bool yes = dialog(DialogPrompt, from, message, initial, typed);
        if (yes) *result = typed;
        return yes;
    }
    void javaScriptConsoleMessage(JavaScriptConsoleMessageLevel level, const QString &message, int line, const QString &source) override {
        emitEvent(EventConsole, view, level, 0, message.toUtf8(), (source + QLatin1Char(':') + QString::number(line)).toUtf8());
    }
    QStringList chooseFiles(FileSelectionMode mode, const QStringList &, const QStringList &types) override {
        QString result;
        const bool yes = askAndWait(view, result, [&](uint64_t id) { emitEvent(EventFiles, id, view, mode, types.join(QLatin1Char('\n')).toUtf8()); });
        return yes ? result.split(QLatin1Char('\n'), Qt::SkipEmptyParts) : QStringList();
    }
};

struct View {
    uint32_t id, window, profile;
    Page *page;
    QWebEngineView *widget;
    QList<QWebEngineFrame> frames;
    QList<std::pair<size_t, size_t>> places;
};
std::unordered_map<uint32_t, View> views;

View *find(uint32_t id) {
    auto i = views.find(id);
    return i == views.end() ? nullptr : &i->second;
}

void reportScroll(uint32_t id) {
    View *v = find(id);
    if (!v) return;
    const double most = v->page->contentsSize().height() - v->widget->height();
    const double at = v->page->scrollPosition().y();
    emitEvent(EventScroll, id, most <= 1 ? -1 : qBound(0, int(at * 100 / most + 0.5), 100));
}

void connectPage(Page *p) {
    const uint32_t id = p->view;
    using P = QWebEnginePage;
    QObject::connect(p, &P::loadStarted, p, [id] { emitEvent(EventStarted, id); });
    QObject::connect(p, &P::loadProgress, p, [id](int n) { emitEvent(EventProgress, id, n); });
    QObject::connect(p, &P::loadFinished, p, [id](bool ok) {
        emitEvent(EventFinished, id, ok);
        reportScroll(id);
    });
    QObject::connect(p, &P::loadingChanged, p, [id, p](const QWebEngineLoadingInfo &i) {
        if (i.status() == QWebEngineLoadingInfo::LoadStartedStatus) return;
        // If a page has still been loading, its end hides that the next one could not be loaded.
        const QUrl next = std::exchange(p->next, {});
        const auto same = [&](const QUrl &u) { return u.matches(next, QUrl::RemoveFragment); };
        if (next.isValid() && i.status() == QWebEngineLoadingInfo::LoadSucceededStatus && !same(i.url()) && !same(p->url()) && !i.isDownload()) {
            // Or that one is only about to begin.
            p->next = next;
            QTimer::singleShot(500, p, [id, p, next] {
                if (p->next != next || p->isLoading()) return;
                p->next.clear();
                emitEvent(EventFailed, id, -1, 0, {}, utf8(next));
            });
        }
        if (i.status() == QWebEngineLoadingInfo::LoadFailedStatus) emitEvent(EventFailed, id, i.errorDomain(), i.errorCode(), i.errorString().toUtf8(), utf8(i.url()));
    });
    QObject::connect(p, &P::urlChanged, p, [id, p](const QUrl &u) {
        if (u.matches(p->next, QUrl::RemoveFragment)) p->next.clear();
        emitEvent(EventUrl, id, 0, 0, utf8(u));
    });
    QObject::connect(p, &P::titleChanged, p, [id](const QString &t) { emitEvent(EventTitle, id, 0, 0, t.toUtf8()); });
    QObject::connect(p, &P::linkHovered, p, [id](const QString &u) { emitEvent(EventHover, id, 0, 0, u.toUtf8()); });
    QObject::connect(p, &P::scrollPositionChanged, p, [id] { reportScroll(id); });
    QObject::connect(p, &P::contentsSizeChanged, p, [id] { reportScroll(id); });
    QObject::connect(p, &P::recentlyAudibleChanged, p, [id](bool on) { emitEvent(EventAudible, id, on); });
    QObject::connect(p, &P::renderProcessTerminated, p, [id](P::RenderProcessTerminationStatus s, int code) {
        if (s != P::NormalTerminationStatus) emitEvent(EventCrashed, id, s, code);
    });
    QObject::connect(p, &P::fullScreenRequested, p, [id](QWebEngineFullScreenRequest r) {
        r.accept();
        emitEvent(EventFullscreen, id, r.toggleOn());
    });
    QObject::connect(p, &P::windowCloseRequested, p, [id] { emitEvent(EventCloseView, id); });
    QObject::connect(p, &P::printRequested, p, [id] { emitEvent(EventPrint, id); });
    QObject::connect(p, &P::pdfPrintingFinished, p, [id](const QString &path, bool ok) { emitEvent(EventPrinted, id, ok, 0, path.toUtf8()); });
    QObject::connect(p, &P::navigationRequested, p, [id, p](QWebEngineNavigationRequest &r) {
        const QByteArray target = utf8(r.url());
        if (!call.navigate(id, text(target), r.navigationType(), r.isMainFrame(), r.isUserInitiated())) return r.reject();
        if (r.isMainFrame() && !r.url().matches(p->url(), QUrl::RemoveFragment)) p->next = r.url();
        r.accept();
    });
    QObject::connect(p, &P::newWindowRequested, p, [id](QWebEngineNewWindowRequest &r) {
        const QByteArray target = utf8(r.requestedUrl());
        // Without `openIn`, no window is made.
        if (View *v = find(call.open(id, text(target), r.destination(), r.isUserInitiated()))) r.openIn(v->page);
    });
    QObject::connect(p, &P::permissionRequested, p, [id](const QWebEnginePermission &permission) {
        const uint64_t q = ask(id, [permission](bool yes, const QString &) { yes ? permission.grant() : permission.deny(); });
        emitEvent(EventPermission, q, id, int(permission.permissionType()), utf8(permission.origin()));
    });
    QObject::connect(p, &P::fileSystemAccessRequested, p, [id](QWebEngineFileSystemAccessRequest r) {
        const QByteArray what = utf8(r.origin()) + '\n' + r.filePath().toLocalFile().toUtf8();
        const uint64_t q = ask(id, [r](bool yes, const QString &) mutable { yes ? r.accept() : r.reject(); });
        emitEvent(EventPermission, q, id, 100 + int(r.accessFlags().toInt()), what);
    });
    QObject::connect(p, &P::registerProtocolHandlerRequested, p, [](QWebEngineRegisterProtocolHandlerRequest r) { r.reject(); });
    QObject::connect(p, &P::certificateError, p, [id](const QWebEngineCertificateError &e) {
        auto error = std::make_shared<QWebEngineCertificateError>(e);
        if (!e.isOverridable() || !e.isMainFrame()) {
            error->rejectCertificate();
            emitEvent(EventCertificate, 0, id, e.isMainFrame() ? 2 : 0, utf8(e.url()), e.description().toUtf8());
            return;
        }
        error->defer();
        const uint64_t q = ask(id, [error](bool yes, const QString &) { yes ? error->acceptCertificate() : error->rejectCertificate(); });
        emitEvent(EventCertificate, q, id, 3, utf8(e.url()), e.description().toUtf8());
    });
    QObject::connect(p, &P::selectClientCertificate, p, [](QWebEngineClientCertificateSelection s) { s.selectNone(); });
    const auto login = [id](const QByteArray &where, bool proxy, QAuthenticator *to) {
        QString result;
        const bool yes = askAndWait(id, result, [&](uint64_t q) { emitEvent(EventLogin, q, id, proxy, where, to->realm().toUtf8()); });
        if (!yes) {
            *to = QAuthenticator(); // the page then shows what the server sends without a login
            return;
        }
        to->setUser(result.section(QLatin1Char('\n'), 0, 0));
        to->setPassword(result.section(QLatin1Char('\n'), 1));
    };
    QObject::connect(p, &P::authenticationRequired, p, [login](const QUrl &u, QAuthenticator *to) { login(utf8(u), false, to); });
    QObject::connect(p, &P::proxyAuthenticationRequired, p, [login](const QUrl &, QAuthenticator *to, const QString &host) { login(host.toUtf8(), true, to); });
}

std::unordered_map<uint64_t, QPointer<QWebEngineDownloadRequest>> downloads;
uint64_t lastDownload = 0;

void watchDownload(QWebEngineDownloadRequest *d) {
    const uint64_t id = ++lastDownload;
    downloads[id] = d;
    const auto changed = [id, d] { emitEvent(EventDownloadChanged, id, d->state(), d->receivedBytes(), d->interruptReasonString().toUtf8()); };
    auto *page = qobject_cast<QWebEnginePage *>(d->page());
    uint32_t view = 0;
    for (const auto &[n, v] : views) if (v.page == page) view = n;
    // `save` has chosen the path already.
    if (d->isSavePageDownload() && d->state() == QWebEngineDownloadRequest::DownloadInProgress) {
        QObject::connect(d, &QWebEngineDownloadRequest::stateChanged, d, changed);
        return;
    }
    QObject::connect(d, &QWebEngineDownloadRequest::stateChanged, d, changed);
    QObject::connect(d, &QWebEngineDownloadRequest::receivedBytesChanged, d, changed);
    emitEvent(EventDownload, id, view, d->totalBytes(), utf8(d->url()), d->suggestedFileName().toUtf8());
}

// ---- Keys ----

// Everything the user does passes here before any widget sees it.
class Keys : public QObject {
public:
    bool quiet = false;
    bool eventFilter(QObject *to, QEvent *e) override {
        // Every event also reaches the widgets one after another.
        if (quiet || !to->isWindowType()) return false;
        int key = 0;
        bool held = false;
        QString typed;
        Qt::KeyboardModifiers m;
        switch (e->type()) {
        case QEvent::KeyPress: {
            auto *k = static_cast<QKeyEvent *>(e);
            key = k->key();
            typed = k->text();
            held = k->isAutoRepeat();
            m = k->modifiers();
            break;
        }
        case QEvent::MouseButtonPress: {
            auto *b = static_cast<QMouseEvent *>(e);
            key = -int(b->button());
            m = b->modifiers();
            break;
        }
        case QEvent::Wheel: {
            auto *w = static_cast<QWheelEvent *>(e);
            if (!w->modifiers()) return false; // never changes scrolling
            key = w->angleDelta().y() > 0 ? -1001 : w->angleDelta().y() < 0 ? -1002 : 0;
            m = w->modifiers();
            break;
        }
        default:
            return false;
        }
        if (!key) return false;
        for (const auto &[id, w] : windows) {
            if (w->windowHandle() != to) continue;
            const QByteArray t = typed.toUtf8();
            return call.key(id, key, modifierBits(m) | (held ? 16 : 0), text(t));
        }
        return false;
    }
};
Keys *keys = nullptr;

// The widget of the engine inside of a view.
QWidget *target(const View *v) { return v->widget->focusProxy() ? v->widget->focusProxy() : v->widget; }

void sendMouse(const View *v, QEvent::Type type, QPointF at, Qt::MouseButton b) {
    QWidget *w = target(v);
    QMouseEvent e(type, at, w->mapToGlobal(at), b, type == QEvent::MouseButtonPress ? Qt::MouseButtons(b) : Qt::NoButton, Qt::NoModifier);
    QApplication::sendEvent(w, &e);
}

// ---- Deleting data ----

// Qt cannot delete what a single site has stored, nor does it tell which cookies there are from the
// last time. The developer tools of the engine can, so this opens them, invisibly, for an empty page.
class Tools : public QObject {
public:
    static inline std::set<Tools *> all;
    // What `done` gets is whether everything worked, and the results in the order of the messages.
    using Done = std::function<void(bool, const QJsonArray &)>;
    Tools(QWebEngineProfile *p, const QJsonArray &messages, Done done) : QObject(qApp), done(std::move(done)), total(int(messages.size())) {
        all.insert(this);
        // Not a `Page`: nothing here belongs to a tab.
        subject = new QWebEnginePage(p, this);
        tools = new QWebEnginePage(p, this);
        code = QStringLiteral(R"((messages => {
            const host = window.InspectorFrontendHost, api = window.DevToolsAPI ?? window.InspectorFrontendAPI;
            if (!host?.sendMessageToBackend || !api?.dispatchMessage) return 'wait';
            const original = api.dispatchMessage, first = 900000000;
            window.results = [];
            window.answers = 0;
            api.dispatchMessage = function (message, ...rest) {
                let answer;
                try { answer = JSON.parse(message); } catch { }
                if (!(answer?.id >= first)) return original.call(this, message, ...rest);
                window.results[answer.id - first] = answer.error ? null : answer.result;
                window.answers++;
            };
            messages.forEach((m, i) => host.sendMessageToBackend(JSON.stringify({ id: first + i, ...m })));
            return 'sent';
        })(%1))").arg(QString::fromUtf8(QJsonDocument(messages).toJson(QJsonDocument::Compact)));
        subject->setHtml(QStringLiteral("<!doctype html>"));
        subject->setDevToolsPage(tools);
        poll.setInterval(40);
        connect(&poll, &QTimer::timeout, this, &Tools::look);
        poll.start();
    }
    ~Tools() override { all.erase(this); }

private:
    void look() {
        if (++rounds > 250) return finish(false, {});
        if (waiting) return;
        waiting = true;
        if (!sent) {
            tools->runJavaScript(code, [this](const QVariant &v) {
                waiting = false;
                sent = v.toString() == QLatin1String("sent");
            });
        } else {
            tools->runJavaScript(QStringLiteral("window.answers >= %1 ? JSON.stringify(window.results) : ''").arg(total), [this](const QVariant &v) {
                waiting = false;
                const QByteArray results = utf8(v.toString());
                if (results.isEmpty()) return;
                const QJsonArray all = QJsonDocument::fromJson(results).array();
                finish(std::all_of(all.begin(), all.end(), [](const QJsonValue &r) { return r.isObject(); }), all);
            });
        }
    }
    void finish(bool ok, const QJsonArray &results) {
        if (!poll.isActive()) return;
        poll.stop();
        done(ok, results);
        deleteLater();
    }
    Done done;
    int total, rounds = 0;
    bool sent = false, waiting = false;
    QWebEnginePage *subject, *tools;
    QString code;
    QTimer poll;
};

Window *window(uint32_t id) {
    auto i = windows.find(id);
    return i == windows.end() ? nullptr : i->second;
}

} // namespace

// ---- Functions for Rust ----

int32_t br_run(Text name, const Setup *setup, const Callbacks *callbacks) {
    call = *callbacks;
    askScheme = bytes(setup->scheme);
    storagePath = bytes(setup->storage);
    cachePath = bytes(setup->cache);
    userAgent = bytes(setup->user_agent);
    languages = bytes(setup->languages);
    using S = QWebEngineUrlScheme;
    for (const QByteArray &name : {askScheme, QByteArray(resourceScheme)}) {
        S questions(name);
        questions.setSyntax(S::Syntax::Path);
        questions.setFlags(S::SecureScheme | S::ContentSecurityPolicyIgnored | S::CorsEnabled | S::FetchApiAllowed);
        S::registerScheme(questions);
    }
    S pages("browser");
    pages.setSyntax(S::Syntax::Path);
    // Web pages can neither link to it nor read it.
    pages.setFlags(S::SecureScheme | S::LocalScheme | S::NoAccessAllowed);
    S::registerScheme(pages);

    static QByteArray program = bytes(name);
    static int argc = 1;
    static char *argv[] = {program.data(), nullptr};
    QApplication app(argc, argv);
    QCoreApplication::setApplicationName(QString::fromUtf8(program));
    QGuiApplication::setDesktopFileName(QString::fromUtf8(program));
    QApplication::setQuitOnLastWindowClosed(false);
    barFont = app.font();
    keys = new Keys;
    app.installEventFilter(keys);
    QTimer::singleShot(0, &app, [] { call.ready(); });
    const int result = app.exec();
    app.removeEventFilter(keys);
    // In this order: pages need their profile, and profiles the application.
    while (!Tools::all.empty()) delete *Tools::all.begin();
    for (auto &[id, v] : views) delete v.widget; // with its page
    views.clear();
    for (auto &[id, w] : windows) delete w;
    windows.clear();
    for (auto &[id, p] : profiles) delete p.engine;
    profiles.clear();
    return result;
}

void br_quit(int32_t code) { QCoreApplication::exit(code); }
void br_wake() {
    QMetaObject::invokeMethod(qApp, [] { emitEvent(EventWake, 0); }, Qt::QueuedConnection);
}
void br_timer(uint64_t id, int32_t ms) {
    QTimer::singleShot(ms, qApp, [id] { emitEvent(EventTimer, id); });
}
void br_versions(void *to, Sink sink) {
    sink(to, text(QByteArray(qWebEngineVersion()) + '\n' + qWebEngineChromiumVersion() + '\n' + qWebEngineChromiumSecurityPatchVersion() + '\n' + qVersion()));
}
void br_clipboard(bool primary, void *to, Sink sink) {
    sink(to, text(QGuiApplication::clipboard()->text(primary ? QClipboard::Selection : QClipboard::Clipboard).toUtf8()));
}
void br_set_clipboard(bool primary, Text t) {
    QGuiApplication::clipboard()->setText(string(t), primary ? QClipboard::Selection : QClipboard::Clipboard);
}

bool br_attribute(Text name, bool on) {
    for (const Attribute &a : attributes) {
        if (bytes(name) != a.name) continue;
        chosenAttributes[a.value] = on;
        for (auto &[id, p] : profiles) if (p.engine) applySettings(p.engine);
        return true;
    }
    return false;
}
void br_engine_font(Text which, Text family) {
    using S = QWebEngineSettings;
    static const std::map<QByteArray, S::FontFamily> all = {{"standard", S::StandardFont}, {"fixed", S::FixedFont}, {"serif", S::SerifFont}, {"sans-serif", S::SansSerifFont}};
    if (auto i = all.find(bytes(which)); i != all.end()) chosenFonts[i->second] = string(family);
    for (auto &[id, p] : profiles) if (p.engine) applySettings(p.engine);
}
void br_engine_font_size(Text which, int32_t pixels) {
    using S = QWebEngineSettings;
    static const std::map<QByteArray, S::FontSize> all = {{"default", S::DefaultFontSize}, {"fixed", S::DefaultFixedFontSize}, {"minimum", S::MinimumFontSize}};
    if (auto i = all.find(bytes(which)); i != all.end()) chosenSizes[i->second] = pixels;
    for (auto &[id, p] : profiles) if (p.engine) applySettings(p.engine);
}
void br_spelling(Text t) {
    spelling = string(t).split(QLatin1Char(' '), Qt::SkipEmptyParts);
    for (auto &[id, p] : profiles) if (p.engine) applySettings(p.engine);
}

// The real font behind a name. In a list, Qt would prefer every real font to an alias of fontconfig. And with a
// style hint, it would ignore most aliases.
static QString realFont(const QString &name) {
    const auto found = [](const QString &n) { return QFontInfo(QFont(QStringList{n})).family(); };
    const QString real = found(name);
    if (real.compare(name, Qt::CaseInsensitive) == 0) return real;
    // These can be the same as what stands for fonts that do not exist.
    static const QStringList usual{QStringLiteral("sans-serif"), QStringLiteral("sans"), QStringLiteral("serif"), QStringLiteral("system-ui")};
    return usual.contains(name) || real != found(QStringLiteral("there is no such font")) ? real : QString();
}

int32_t br_font(Text families, double points, int32_t pixels) {
    QFont f = QApplication::font();
    QStringList names, known;
    for (const QString &n : string(families).split(QLatin1Char(','))) names.append(n.trimmed());
    for (const QString &n : names)
        if (const QString real = realFont(n); !real.isEmpty()) known.append(real);
    // If there is none, the name may still be an alias for the usual font.
    f.setFamilies(known.isEmpty() ? names : known);
    pixels ? f.setPixelSize(pixels) : f.setPointSizeF(points);
    barFont = f;
    for (auto &[id, w] : windows) w->input->setFont(f);
    return QFontMetrics(f).height();
}
int32_t br_measure(Text t, bool bold) {
    QFont f = barFont;
    f.setBold(bold);
    return QFontMetrics(f).horizontalAdvance(string(t));
}

bool br_is_dark() {
    return QGuiApplication::styleHints()->colorScheme() == Qt::ColorScheme::Dark;
}
void br_window_open(uint32_t id, uint32_t background) {
    auto *w = new Window(id);
    w->setPalette(QColor::fromRgba(background));
    w->input->setFont(barFont);
    windows[id] = w;
    w->show();
}
void br_window_close(uint32_t id) {
    if (Window *w = window(id)) {
        std::vector<uint32_t> inside;
        for (const auto &[viewId, v] : views) if (v.window == id) inside.push_back(viewId);
        for (uint32_t v : inside) br_view_close(v);
        windows.erase(id);
        w->closing = true;
        w->close();
        w->deleteLater();
    }
}
void br_window_title(uint32_t id, Text t) {
    if (Window *w = window(id)) w->setWindowTitle(string(t));
}
void br_window_fullscreen(uint32_t id, bool on) {
    if (Window *w = window(id)) w->setWindowState(on ? w->windowState() | Qt::WindowFullScreen : w->windowState() & ~Qt::WindowFullScreen);
    if (on) return;
    // A page that has asked for it does not notice by itself that it has ended.
    for (auto &[_, v] : views) {
        if (v.window == id) v.page->triggerAction(QWebEnginePage::ExitFullScreen);
    }
}
void br_window_activate(uint32_t id) {
    if (Window *w = window(id)) {
        w->raise();
        w->activateWindow();
    }
}
int32_t br_window_width(uint32_t id) {
    Window *w = window(id);
    return w ? w->width() : 0;
}

void br_draw(uint32_t id, uint8_t area, int32_t lines, int32_t height, uint32_t background, bool atTop, const Item *items, size_t count) {
    Window *w = window(id);
    if (!w || area > 2) return;
    Bar *b = w->bars[area];
    const bool moved = b->lines != lines || b->lineHeight != height || (area == AreaOver && w->isOverAtTop != atTop);
    if (area == AreaOver) w->isOverAtTop = atTop;
    b->lines = lines;
    b->lineHeight = qMax(1, height);
    b->background = QColor::fromRgba(background);
    b->pieces.clear();
    for (size_t i = 0; i < count; i++) {
        const Item &n = items[i];
        b->pieces.append({n.line, n.x, n.width, string(n.text), QColor::fromRgba(n.foreground), QColor::fromRgba(n.background), n.bold != 0, n.elide, n.align});
    }
    b->setVisible(lines > 0);
    if (moved) w->arrange();
    b->update();
}

void br_input_show(uint32_t id, uint8_t area, int32_t line, int32_t x, int32_t width, bool secret, uint32_t foreground, uint32_t background) {
    Window *w = window(id);
    if (!w || area > 2) return;
    Bar *b = w->bars[area];
    Input *i = w->input;
    if (i->parentWidget() != b) i->setParent(b);
    i->setEchoMode(secret ? QLineEdit::Password : QLineEdit::Normal);
    i->setGeometry(x, line * b->lineHeight, width, b->lineHeight);
    QPalette p = i->palette();
    p.setColor(QPalette::Text, QColor::fromRgba(foreground));
    p.setColor(QPalette::Base, QColor::fromRgba(background));
    i->setPalette(p);
    i->show();
    i->setFocus();
}
void br_input_set(uint32_t id, Text t, int32_t cursor, int32_t selected) {
    if (Window *w = window(id)) {
        const QString s = string(t);
        w->input->setText(s);
        w->input->setCursorPosition(cursor < 0 ? int(s.size()) : cursor);
        if (selected) w->input->setSelection(w->input->cursorPosition() - selected, selected);
    }
}
void br_input_cursor(uint32_t id, uint8_t shape, int32_t width, int32_t blink, uint32_t colour) {
    if (Window *w = window(id)) w->input->setLook(shape, width, blink, QColor::fromRgba(colour));
}
// These two return the text, so there is no event for it.
void br_input_insert(uint32_t id, Text t, void *to, Sink sink) {
    Window *w = window(id);
    if (!w) return;
    const QSignalBlocker quiet(w->input);
    w->input->insert(string(t));
    w->input->light();
    sink(to, text(w->input->text().toUtf8()));
}
bool br_input_edit(uint32_t id, Text action, bool select, bool spaces, void *to, Sink sink) {
    Window *w = window(id);
    if (!w) return false;
    const QSignalBlocker quiet(w->input);
    const bool done = w->input->edit(bytes(action), select, spaces);
    sink(to, text(w->input->text().toUtf8()));
    return done;
}
int64_t br_input_at(uint32_t id) {
    Window *w = window(id);
    return w ? w->input->at() : 0;
}
void br_input_hide(uint32_t id) {
    if (Window *w = window(id)) {
        w->input->end();
        if (w->current) w->current->setFocus();
    }
}

// The scripts of a single page would not run in frames that have a process of their own.
void br_scripts(uint32_t profileId, const Script *scripts, size_t count) {
    QWebEngineScriptCollection *all = profile(profileId).engine->scripts();
    all->clear();
    for (size_t i = 0; i < count; i++) {
        QWebEngineScript s;
        s.setName(QString::number(i));
        s.setSourceCode(string(scripts[i].code));
        s.setWorldId(scripts[i].world);
        s.setInjectionPoint(QWebEngineScript::DocumentCreation);
        s.setRunsOnSubFrames(true);
        all->insert(s);
    }
}
void br_view_open(uint32_t id, uint32_t windowId, uint32_t profileId) {
    Window *w = window(windowId);
    if (!w) return;
    Profile &p = profile(profileId);
    p.views++;
    auto *widget = new QWebEngineView(w);
    auto *page = new Page(p.engine, widget, id);
    views[id] = {id, windowId, profileId, page, widget, {}, {}};
    connectPage(page);
    widget->setPage(page);
    widget->setContextMenuPolicy(Qt::NoContextMenu);
    widget->setAcceptDrops(false);
    widget->hide();
    widget->setGeometry(w->content());
    w->arrange();
}
void br_view_move(uint32_t id, uint32_t windowId) {
    View *v = find(id);
    Window *w = window(windowId);
    if (!v || !w) return;
    if (Window *old = window(v->window); old && old->current == v->widget) old->current = nullptr;
    v->window = windowId;
    v->widget->setParent(w);
    v->widget->hide();
    v->widget->setGeometry(w->content());
    w->arrange();
}
void br_view_close(uint32_t id) {
    View *v = find(id);
    if (!v) return;
    for (auto i = questions.begin(); i != questions.end();) {
        if (i->second.view != id) { ++i; continue; }
        auto answer = std::move(i->second.answer);
        i = questions.erase(i);
        answer(false, {});
    }
    const uint32_t profileId = v->profile;
    if (Window *w = window(v->window); w && w->current == v->widget) w->current = nullptr;
    v->widget->hide();
    QObject::disconnect(v->page, nullptr, v->page, nullptr);
    // Deleting the page is what ends its scripts, so this also counts as closed for the profile.
    QWebEngineProfile *engine = nullptr;
    Profile &p = profiles[profileId];
    if (--p.views == 0 && profileId != 0) {
        engine = p.engine;
        profiles.erase(profileId);
    }
    QObject::connect(v->widget, &QObject::destroyed, qApp, [engine] { if (engine) engine->deleteLater(); });
    v->widget->deleteLater();
    views.erase(id);
}
void br_view_show(uint32_t windowId, uint32_t id) {
    Window *w = window(windowId);
    View *v = find(id);
    if (!w || !v || w->current == v->widget) return;
    QWidget *old = w->current;
    w->current = v->widget;
    w->arrange();
    v->widget->show();
    if (old) old->hide();
    if (w->input->isHidden()) v->widget->setFocus();
}
void br_view_focus(uint32_t id) {
    if (View *v = find(id)) v->widget->setFocus();
}

void br_load(uint32_t id, Text t) {
    if (View *v = find(id)) v->page->load(url(t));
}
void br_html(uint32_t id, Text html, Text base) {
    if (View *v = find(id)) v->page->setHtml(string(html), url(base));
}
void br_go(uint32_t id, int32_t steps) {
    View *v = find(id);
    if (!v) return;
    QWebEngineHistory *h = v->page->history();
    const int to = qBound(0, h->currentItemIndex() + steps, h->count() - 1);
    if (to != h->currentItemIndex()) h->goToItem(h->itemAt(to));
}
void br_reload(uint32_t id, bool everything) {
    if (View *v = find(id)) v->page->triggerAction(everything ? QWebEnginePage::ReloadAndBypassCache : QWebEnginePage::Reload);
}
void br_stop(uint32_t id) {
    if (View *v = find(id)) v->page->triggerAction(QWebEnginePage::Stop);
}
void br_history(uint32_t id, void *to, Sink sink) {
    View *v = find(id);
    if (!v) return;
    QWebEngineHistory *h = v->page->history();
    QByteArray result = QByteArray::number(h->currentItemIndex());
    for (const QWebEngineHistoryItem &i : h->items()) result += '\n' + utf8(i.url()) + '\t' + i.title().simplified().toUtf8();
    sink(to, text(result));
}
void br_page(uint32_t id, bool javascript, bool images, bool autoplay, bool dark) {
    View *v = find(id);
    if (!v) return;
    QWebEngineSettings *s = v->page->settings();
    const auto set = [s](QWebEngineSettings::WebAttribute a, bool on) { if (s->testAttribute(a) != on) s->setAttribute(a, on); };
    set(QWebEngineSettings::JavascriptEnabled, javascript);
    set(QWebEngineSettings::AutoLoadImages, images);
    set(QWebEngineSettings::PlaybackRequiresUserGesture, !autoplay);
    set(QWebEngineSettings::ForceDarkMode, dark);
}
void br_background(uint32_t id, uint32_t colour) {
    if (View *v = find(id)) v->page->setBackgroundColor(QColor::fromRgba(colour));
}
void br_zoom(uint32_t id, double factor) {
    if (View *v = find(id)) v->page->setZoomFactor(factor);
}
void br_mute(uint32_t id, bool on) {
    if (View *v = find(id)) v->page->setAudioMuted(on);
}

size_t br_frames(uint32_t id) {
    View *v = find(id);
    if (!v) return 0;
    v->frames = {v->page->mainFrame()};
    v->places = {{0, 0}};
    for (qsizetype i = 0; i < v->frames.size() && i < 200; i++) {
        const QList<QWebEngineFrame> inner = v->frames[i].children();
        for (size_t n = 0; n < size_t(inner.size()); n++) v->places.append({size_t(i), n});
        v->frames += inner;
    }
    return size_t(v->frames.size());
}
size_t br_frame_place(uint32_t id, size_t frame, bool parent) {
    View *v = find(id);
    if (!v || frame >= size_t(v->places.size())) return 0;
    return parent ? v->places[qsizetype(frame)].first : v->places[qsizetype(frame)].second;
}
void br_frame_url(uint32_t id, size_t frame, void *to, Sink sink) {
    View *v = find(id);
    if (v && frame < size_t(v->frames.size()) && v->frames[qsizetype(frame)].isValid()) sink(to, text(utf8(v->frames[qsizetype(frame)].url())));
}
void br_script(uint32_t id, size_t frame, uint32_t world, Text code, uint64_t reply) {
    View *v = find(id);
    if (!v) return;
    const auto answer = [reply, frame](const QVariant &r) {
        if (!reply) return;
        const QByteArray json = QJsonDocument(QJsonArray{QJsonValue::fromVariant(r)}).toJson(QJsonDocument::Compact).slice(1).chopped(1);
        emitEvent(EventReply, reply, int64_t(frame), r.isValid(), json);
    };
    if (frame == 0) return v->page->runJavaScript(string(code), world, answer);
    if (frame < size_t(v->frames.size()) && v->frames[qsizetype(frame)].isValid()) v->frames[qsizetype(frame)].runJavaScript(string(code), world, answer);
    else answer({});
}

void br_find(uint32_t id, Text t, bool backward, bool exact) {
    View *v = find(id);
    if (!v) return;
    QWebEnginePage::FindFlags flags;
    if (backward) flags |= QWebEnginePage::FindBackward;
    if (exact) flags |= QWebEnginePage::FindCaseSensitively;
    v->page->findText(string(t), flags, [id](const QWebEngineFindTextResult &r) { emitEvent(EventFound, id, r.activeMatch(), r.numberOfMatches()); });
}
void br_click(uint32_t id, double x, double y) {
    View *v = find(id);
    if (!v) return;
    const QPointF at = QPointF(x, y) * v->page->zoomFactor();
    keys->quiet = true;
    sendMouse(v, QEvent::MouseMove, at, Qt::NoButton);
    sendMouse(v, QEvent::MouseButtonPress, at, Qt::LeftButton);
    sendMouse(v, QEvent::MouseButtonRelease, at, Qt::LeftButton);
    keys->quiet = false;
}
void br_hover(uint32_t id, double x, double y) {
    if (View *v = find(id)) sendMouse(v, QEvent::MouseMove, QPointF(x, y) * v->page->zoomFactor(), Qt::NoButton);
}
void br_press(uint32_t id, int32_t key, uint32_t m, Text t) {
    View *v = find(id);
    if (!v) return;
    keys->quiet = true;
    QWidget *w = target(v);
    QKeyEvent down(QEvent::KeyPress, key, modifiers(m), string(t)), up(QEvent::KeyRelease, key, modifiers(m), string(t));
    QApplication::sendEvent(w, &down);
    QApplication::sendEvent(w, &up);
    keys->quiet = false;
}
void br_edit(uint32_t id, Text action) {
    using P = QWebEnginePage;
    static const std::map<QByteArray, P::WebAction> all = {{"copy", P::Copy}, {"cut", P::Cut}, {"paste", P::Paste}, {"undo", P::Undo}, {"redo", P::Redo}, {"select-all", P::SelectAll}, {"unselect", P::Unselect}};
    View *v = find(id);
    if (auto i = all.find(bytes(action)); v && i != all.end()) v->page->triggerAction(i->second);
}
void br_save(uint32_t id, Text path, int32_t format) {
    if (View *v = find(id)) v->page->save(string(path), QWebEngineDownloadRequest::SavePageFormat(format));
}
void br_print(uint32_t id, Text path) {
    if (View *v = find(id)) v->page->printToPdf(string(path));
}
void br_fetch(uint32_t id, Text t, Text name) {
    if (View *v = find(id)) v->page->download(url(t), string(name));
}
void br_inspect(uint32_t id, uint32_t tools) {
    View *v = find(id), *t = find(tools);
    if (v && t) v->page->setDevToolsPage(t->page);
}

void br_answer(uint64_t id, bool yes, Text t) {
    auto i = questions.find(id);
    if (i == questions.end()) return;
    auto answer = std::move(i->second.answer);
    questions.erase(i);
    answer(yes, string(t));
}
void br_download(uint64_t id, Text path) {
    auto i = downloads.find(id);
    if (i == downloads.end() || !i->second) return;
    QWebEngineDownloadRequest *d = i->second;
    if (!path.size) return d->cancel();
    const QFileInfo file(string(path));
    d->setDownloadDirectory(file.path());
    d->setDownloadFileName(file.fileName());
    d->accept();
}

void br_cookies(uint32_t id, void *to, Sink sink) {
    QByteArray result;
    for (const QNetworkCookie &c : profiles[id].cookies) result += c.domain().toUtf8() + '\t' + c.path().toUtf8() + '\t' + c.name() + '\n';
    sink(to, text(result));
}
void br_cookie_delete(uint32_t id, Text domain, Text path, Text name) {
    Profile &p = profiles[id];
    for (const QNetworkCookie &c : QList<QNetworkCookie>(p.cookies)) {
        if (c.domain() == string(domain) && c.path() == string(path) && c.name() == bytes(name)) p.engine->cookieStore()->deleteCookie(c);
    }
}
void br_clear(uint32_t id, Text origins, uint64_t request) {
    // Everything but cookies, which are deleted one by one, as some may stay.
    const QString types = QStringLiteral("file_systems,indexeddb,local_storage,shader_cache,websql,service_workers,cache_storage,interest_groups,shared_storage,storage_buckets");
    QJsonArray messages;
    for (const QString &o : string(origins).split(QLatin1Char('\n'), Qt::SkipEmptyParts))
        messages.append(QJsonObject{{"method", "Storage.clearDataForOrigin"}, {"params", QJsonObject{{"origin", o}, {"storageTypes", types}}}});
    new Tools(profile(id).engine, messages, [request](bool ok, const QJsonArray &) { emitEvent(EventCleared, request, ok); });
}
void br_cookies_load(uint32_t id, uint64_t request) {
    profile(id);
    new Tools(profiles[id].engine, {QJsonObject{{"method", "Network.getAllCookies"}}}, [id, request](bool ok, const QJsonArray &results) {
        Profile &p = profiles[id];
        const QJsonArray all = results.at(0)[QLatin1String("cookies")].toArray();
        for (const QJsonValue &v : all) {
            QNetworkCookie c(utf8(v[QLatin1String("name")].toString()));
            c.setDomain(v[QLatin1String("domain")].toString());
            c.setPath(v[QLatin1String("path")].toString());
            c.setSecure(v[QLatin1String("secure")].toBool());
            if (std::none_of(p.cookies.begin(), p.cookies.end(), [&](const QNetworkCookie &o) { return o.hasSameIdentifier(c); })) p.cookies.append(c);
        }
        emitEvent(EventCleared, request, ok);
    });
}
void br_clear_cache(uint32_t id) { profile(id).engine->clearHttpCache(); }
void br_clear_visited(uint32_t id) { profile(id).engine->clearAllVisitedLinks(); }
