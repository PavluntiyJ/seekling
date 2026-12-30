#include "window.h"
#include "files.h"
#include <QActionGroup>
#include <QApplication>
#include <QButtonGroup>
#include <QClipboard>
#include <QCloseEvent>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDBusPendingCallWatcher>
#include <QDBusPendingReply>
#include <QDateTime>
#include <QDesktopServices>
#include <QDialog>
#include <QDialogButtonBox>
#include <QDir>
#include <QEventLoop>
#include <QFile>
#include <QFileDialog>
#include <QHBoxLayout>
#include <QHeaderView>
#include <QInputDialog>
#include <QLabel>
#include <QLineEdit>
#include <QListWidget>
#include <QLocale>
#include <QMenu>
#include <QMessageBox>
#include <QPointer>
#include <QProgressBar>
#include <QPushButton>
#include <QRegularExpression>
#include <QScrollBar>
#include <QStatusBar>
#include <QSystemTrayIcon>
#include <QToolBar>
#include <QToolButton>
#include <QTreeView>
#include <QUrl>
#include <QWindow>

// The buttons above the list, and the query each one adds. The same as on Windows but for the programs.
static const struct { const char *name, *query; } FILTERS[] = {
    {QT_TRANSLATE_NOOP("Window", "All"), ""},
    {QT_TRANSLATE_NOOP("Window", "Folders"), "folder:"},
    {QT_TRANSLATE_NOOP("Window", "Documents"), "ext:pdf;doc;docx;xls;xlsx;ppt;pptx;odt;ods;odp;txt;md;rtf;csv;epub"},
    {QT_TRANSLATE_NOOP("Window", "Pictures"), "ext:png;jpg;jpeg;gif;webp;bmp;svg;ico;tif;tiff;heic;avif;psd;raw"},
    {QT_TRANSLATE_NOOP("Window", "Video"), "ext:mp4;mkv;avi;mov;wmv;webm;m4v;mpg;mpeg;flv"},
    {QT_TRANSLATE_NOOP("Window", "Audio"), "ext:mp3;flac;wav;ogg;m4a;aac;wma;opus;mid"},
    {QT_TRANSLATE_NOOP("Window", "Archives"), "ext:zip;7z;rar;tar;gz;xz;bz2;zst;iso;cab"},
    {QT_TRANSLATE_NOOP("Window", "Programs"), "ext:appimage;desktop;sh;run;deb;rpm;flatpakref;exe;msi"},
};
// More at once is hardly meant, and each one may be opened or moved.
static constexpr int MAX_SELECTED = 10000;
static const QByteArray SORTS[] = {"name", "path", "size", "date", "runs"};
// As many as on Windows.
static constexpr int MAX_SAVED = 50, MAX_OWN = 50, MAX_RECENT = 20;

// A search as a menu shows it: not too long, and a single & would underline a letter.
static QString brief(const QString &text) {
    QString s = shown(text.toUtf8());
    if (s.size() > 60) s = s.left(59) + u'…';
    return s.replace(u'&', QStringLiteral("&&"));
}

// Makes the settings readable for the user only. Qt would let everybody read a new file, but keeps the rights of one that is there.
static QString own_only(const QString &path) {
    QFile f(path);
    const auto rights = QFile::ReadOwner | QFile::WriteOwner;
    if (!f.exists() && f.open(QIODevice::WriteOnly | QIODevice::NewOnly, rights)) f.close();
    f.setPermissions(rights);
    return path;
}

Window::Window(const QString &program, const QString &data, QWidget *parent)
    : QMainWindow(parent), settings_(own_only(data + QStringLiteral("/settings.ini")), QSettings::IniFormat), server_(program, data + QStringLiteral("/index.sfidx")) {
    setWindowTitle(QStringLiteral("Seekling"));
    resize(1000, 640);
    model_ = new Model(&server_, this);

    auto *bar = addToolBar(tr("Search"));
    bar->setObjectName(QStringLiteral("search"));
    bar->setMovable(false);
    bar->setContextMenuPolicy(Qt::PreventContextMenu);
    box_ = new QLineEdit;
    box_->setPlaceholderText(tr("Search files and folders…"));
    box_->setAccessibleName(tr("Search"));
    box_->setClearButtonEnabled(true);
    box_->setMaxLength(4096);
    box_->addAction(QIcon::fromTheme(QStringLiteral("search"), QIcon::fromTheme(QStringLiteral("edit-find"))), QLineEdit::LeadingPosition);
    box_->installEventFilter(this);
    bar->addWidget(box_);
    auto *star = new QToolButton;
    star->setIcon(QIcon::fromTheme(QStringLiteral("bookmarks"), QIcon::fromTheme(QStringLiteral("user-bookmarks"))));
    if (star->icon().isNull()) star->setText(QStringLiteral("☆"));
    star->setToolTip(tr("Saved and recent searches (Ctrl+D)"));
    star->setAccessibleName(tr("Saved and recent searches"));
    star->setPopupMode(QToolButton::InstantPopup);
    star->setStyleSheet(QStringLiteral("QToolButton::menu-indicator{image:none}"));
    star->setShortcut(QKeySequence(Qt::CTRL | Qt::Key_D));
    searches_ = new QMenu(this);
    searches_->setObjectName(QStringLiteral("searches"));
    connect(searches_, &QMenu::aboutToShow, this, &Window::fillSearches);
    star->setMenu(searches_);
    bar->addWidget(star);
    auto *gear = new QToolButton;
    gear->setIcon(QIcon::fromTheme(QStringLiteral("application-menu"), QIcon::fromTheme(QStringLiteral("open-menu-symbolic"))));
    if (gear->icon().isNull()) gear->setText(QStringLiteral("☰"));
    gear->setToolTip(tr("Menu"));
    gear->setAccessibleName(tr("Menu"));
    gear->setPopupMode(QToolButton::InstantPopup);
    gear->setStyleSheet(QStringLiteral("QToolButton::menu-indicator{image:none}"));
    menu_ = new QMenu(this);
    gear->setMenu(menu_);
    bar->addWidget(gear);

    auto *middle = new QWidget;
    auto *all = new QVBoxLayout(middle);
    all->setContentsMargins(0, 0, 0, 0);
    all->setSpacing(0);
    news_bar_ = new QFrame;
    news_bar_->setFrameShape(QFrame::StyledPanel);
    auto *news = new QHBoxLayout(news_bar_);
    news_text_ = new QLabel;
    news_text_->setTextFormat(Qt::PlainText);
    auto *get = new QPushButton(QIcon::fromTheme(QStringLiteral("download")), tr("Open download page"));
    auto *later = new QPushButton(tr("Dismiss"));
    news->addWidget(news_text_, 1);
    news->addWidget(get);
    news->addWidget(later);
    news_bar_->hide();
    connect(get, &QPushButton::clicked, this, [this] { QDesktopServices::openUrl(QUrl(QString::fromLatin1(RELEASES))); news_bar_->hide(); });
    connect(later, &QPushButton::clicked, news_bar_, &QWidget::hide);
    all->addWidget(news_bar_);
    auto *pills = new QHBoxLayout;
    pills->setContentsMargins(6, 4, 6, 4);
    filters_ = new QButtonGroup(this);
    for (int i = 0; i < int(std::size(FILTERS)); ++i) {
        auto *b = new QToolButton;
        b->setText(tr(FILTERS[i].name));
        b->setCheckable(true);
        b->setAutoRaise(true);
        b->setShortcut(QKeySequence(Qt::CTRL | Qt::Key(Qt::Key_1 + i)));
        b->setToolTip(QStringLiteral("Ctrl+%1").arg(i + 1));
        filters_->addButton(b, i);
        pills->addWidget(b);
    }
    filters_->button(0)->setChecked(true);
    pills->addStretch();
    all->addLayout(pills);
    buildList();
    all->addWidget(list_, 1);
    setCentralWidget(middle);

    status_ = new QLabel;
    status_->setTextFormat(Qt::PlainText);
    note_ = new QLabel;
    note_->setTextFormat(Qt::PlainText);
    busy_ = new QProgressBar;
    busy_->setRange(0, 0);
    busy_->setMaximumWidth(120);
    busy_->setTextVisible(false);
    busy_->hide();
    statusBar()->addWidget(status_, 1);
    statusBar()->addPermanentWidget(note_);
    statusBar()->addPermanentWidget(busy_);
    buildMenu();

    typing_.setSingleShot(true);
    again_.setSingleShot(true);
    connect(&typing_, &QTimer::timeout, this, &Window::search);
    connect(&again_, &QTimer::timeout, this, &Window::refresh);
    connect(box_, &QLineEdit::textChanged, this, [this](const QString &t) {
        stale_ = true;
        pending_ = Pending::None;
        // Reading files starts only when the typing has stopped for a moment.
        static const QRegularExpression slow(QStringLiteral("(content|\\bdc|\\bda):"), QRegularExpression::CaseInsensitiveOption);
        late_ = t.contains(slow);
        // Or one of the user's own filters does.
        const QStringList mine = own();
        for (int i = 0; i + 1 < mine.size(); i += 2) late_ = late_ || (t.contains(mine[i] + u':', Qt::CaseInsensitive) && mine[i + 1].contains(slow));
        typing_.start(late_ ? 400 : 0);
    });
    connect(filters_, &QButtonGroup::idClicked, this, [this] { pending_ = Pending::None; search(); });
    connect(&server_, &Server::found, this, &Window::take);
    connect(&server_, &Server::bad, this, [this](quint64 id, const QString &why) {
        if (id != id_) return;
        if (answered()) pending_ = Pending::None;
        wrong_ = why;
        count_ = 0;
        model_->show(id, 0);
        status();
        emit searched();
    });
    connect(&server_, &Server::filter, this, [this](quint64 id, const QString &name, const QString &query) {
        if (id != id_) return;
        if (answered()) pending_ = Pending::None;
        made_ = name;
        made_query_ = query;
        wrong_ = query.isEmpty() ? tr("Ctrl+D removes the filter %1:").arg(name) : tr("Ctrl+D saves this as the filter %1:").arg(name);
        count_ = 0;
        model_->show(id, 0);
        status();
        emit searched();
    });
    connect(&server_, &Server::state, this, [this](bool scanning, quint64 files, quint64 denied, quint64 unwatched) {
        scanning_ = scanning;
        if (!scanning) { files_ = files; denied_ = denied; unwatched_ = unwatched; }
        status();
    });
    // Asking the disk again after every change would never end, so such results wait for the next search.
    connect(&server_, &Server::changed, this, [this] { if (!late_ && !again_.isActive()) again_.start(300); });
    connect(&server_, &Server::restarted, this, [this] { again_.start(300); });
    connect(&server_, &Server::failed, this, &Window::complain);
    connect(model_, &Model::stale, this, [this] { if (!again_.isActive()) again_.start(300); });
    connect(model_, &Model::loaded, this, &Window::restoreSelection);
    connect(&news_, &News::answered, this, [this](const QString &v) {
        if (!updates_->isChecked()) return;
        if (!v.isEmpty()) banner(v);
    });
    // Without a network it is tried again an hour later.
    connect(&news_, &News::unreached, this, [this] { settings_.remove(QStringLiteral("updates/checked")); });
    hourly_.setInterval(3600 * 1000);
    connect(&hourly_, &QTimer::timeout, this, &Window::lookForNews);

    restoreGeometry(settings_.value(QStringLiteral("window/geometry")).toByteArray());
    list_->header()->restoreState(settings_.value(QStringLiteral("window/columns")).toByteArray());
    sorted_ = list_->header()->sortIndicatorSection();
    list_->setColumnHidden(Model::Opened, !settings_.value(QStringLiteral("view/opened"), false).toBool());
    box_->setFocus();
}

void Window::buildList() {
    list_ = new QTreeView;
    list_->setModel(model_);
    list_->setAccessibleName(tr("Results"));
    list_->setRootIsDecorated(false);
    list_->setUniformRowHeights(true);
    list_->setAllColumnsShowFocus(true);
    list_->setAlternatingRowColors(true);
    list_->setFrameShape(QFrame::NoFrame);
    list_->setSelectionMode(QAbstractItemView::ExtendedSelection);
    list_->setDragEnabled(true);
    list_->setDragDropMode(QAbstractItemView::DragOnly);
    // Moving is left to the programs that files are dropped on, never done by accident.
    list_->setDefaultDropAction(Qt::CopyAction);
    list_->setTextElideMode(Qt::ElideMiddle);
    list_->setContextMenuPolicy(Qt::CustomContextMenu);
    list_->installEventFilter(this);
    list_->setSortingEnabled(false);
    auto *h = list_->header();
    h->setSectionsClickable(true);
    h->setSortIndicatorShown(true);
    h->setSortIndicator(0, Qt::AscendingOrder);
    h->setStretchLastSection(false);
    h->setSectionResizeMode(Model::Folder, QHeaderView::Stretch);
    h->resizeSection(Model::Name, 340);
    h->resizeSection(Model::Size, 90);
    h->resizeSection(Model::Time, 150);
    h->resizeSection(Model::Opened, 80);
    connect(h, &QHeaderView::sectionClicked, this, &Window::click);
    // In the place of the results while there is nothing to search.
    choose_ = new QPushButton(QIcon::fromTheme(QStringLiteral("folder-sync")), tr("Choose folders…"));
    connect(choose_, &QPushButton::clicked, this, &Window::chooseFolders);
    choose_->hide();
    (new QVBoxLayout(list_->viewport()))->addWidget(choose_, 0, Qt::AlignCenter);
    connect(list_, &QTreeView::activated, this, &Window::open);
    connect(list_, &QTreeView::customContextMenuRequested, this, &Window::menuAt);
}

void Window::click(int column) {
    // The largest and the newest are what people look for first.
    if (column != sorted_ && column >= Model::Size) list_->header()->setSortIndicator(column, Qt::DescendingOrder);
    sorted_ = column;
    search();
}

void Window::buildMenu() {
    row_menu_ = new QMenu(this);
    auto add = [this](const char *icon, const QString &text, const QList<QKeySequence> &keys, auto slot) {
        auto *a = new QAction(QIcon::fromTheme(QString::fromLatin1(icon)), text, list_);
        a->setShortcuts(keys);
        a->setShortcutContext(Qt::WidgetShortcut);
        connect(a, &QAction::triggered, this, slot);
        list_->addAction(a);
        row_menu_->addAction(a);
        return a;
    };
    // Enter is the list's own.
    row_menu_->addAction(QIcon::fromTheme(QStringLiteral("document-open")), tr("Open"), this, &Window::open);
    add("folder-open", tr("Show in folder"), {QKeySequence(Qt::CTRL | Qt::Key_Return), QKeySequence(Qt::CTRL | Qt::Key_Enter)}, [this] { reveal(); });
    row_menu_->addSeparator();
    add("edit-copy", tr("Copy"), {QKeySequence::Copy}, [this] { copy(false); });
    add("edit-cut", tr("Cut"), {QKeySequence::Cut}, [this] { copy(true); });
    add("edit-copy-path", tr("Copy path"), {QKeySequence(Qt::CTRL | Qt::SHIFT | Qt::Key_C)}, [this] { copyPaths(); });
    row_menu_->addSeparator();
    add("edit-rename", tr("Rename…"), {QKeySequence(Qt::Key_F2)}, [this] { rename(); });
    add("user-trash", tr("Move to trash…"), {QKeySequence::Delete}, [this] { trash(); });

    menu_->addAction(QIcon::fromTheme(QStringLiteral("folder-sync")), tr("Indexed folders…"), this, &Window::chooseFolders);
    auto *scan = menu_->addAction(QIcon::fromTheme(QStringLiteral("view-refresh")), tr("Scan again"), this, [this] { server_.scan(); });
    scan->setShortcut(QKeySequence(Qt::Key_F5));
    addAction(scan);
    menu_->addSeparator();
    hidden_ = menu_->addAction(tr("Show hidden files"));
    hidden_->setCheckable(true);
    hidden_->setChecked(settings_.value(QStringLiteral("view/hidden"), false).toBool());
    // As in KDE's own programs.
    hidden_->setShortcuts({QKeySequence(Qt::ALT | Qt::Key_Period), QKeySequence(Qt::CTRL | Qt::Key_H)});
    addAction(hidden_);
    connect(hidden_, &QAction::toggled, this, [this](bool on) { settings_.setValue(QStringLiteral("view/hidden"), on); search(); });
    auto *column = menu_->addAction(tr("Times Opened column"));
    column->setCheckable(true);
    column->setChecked(settings_.value(QStringLiteral("view/opened"), false).toBool());
    connect(column, &QAction::toggled, this, [this](bool on) {
        settings_.setValue(QStringLiteral("view/opened"), on);
        list_->setColumnHidden(Model::Opened, !on);
        // Sorted by something that can't be seen would be a riddle.
        if (on || list_->header()->sortIndicatorSection() != Model::Opened) return;
        list_->header()->setSortIndicator(Model::Name, Qt::AscendingOrder);
        sorted_ = Model::Name;
        search();
    });
    counting_ = menu_->addAction(tr("Count what I open"));
    counting_->setCheckable(true);
    counting_->setChecked(settings_.value(QStringLiteral("runs/count"), true).toBool());
    connect(counting_, &QAction::toggled, this, [this](bool on) { settings_.setValue(QStringLiteral("runs/count"), on); });
    menu_->addAction(tr("Forget what I opened"), this, [this] { server_.forget(); });
    menu_->addSeparator();
    tray_action_ = menu_->addAction(tr("Keep running when closed"));
    tray_action_->setCheckable(true);
    tray_action_->setEnabled(QSystemTrayIcon::isSystemTrayAvailable());
    connect(tray_action_, &QAction::toggled, this, &Window::setTray);
    tray_action_->setChecked(tray_action_->isEnabled() && settings_.value(QStringLiteral("window/tray"), false).toBool());
    updates_ = menu_->addAction(tr("Look for new versions"));
    updates_->setCheckable(true);
    updates_->setChecked(settings_.value(QStringLiteral("updates/on"), false).toBool());
    connect(updates_, &QAction::toggled, this, &Window::setUpdates);
    menu_->addSeparator();
    auto *h = menu_->addAction(QIcon::fromTheme(QStringLiteral("help-contents")), tr("Search help"), this, &Window::help);
    h->setShortcut(QKeySequence(Qt::Key_F1));
    addAction(h);
    menu_->addAction(QIcon::fromTheme(QStringLiteral("help-about")), tr("About Seekling"), this, [this] {
        QMessageBox::about(this, tr("About Seekling"), tr("<h3>Seekling %1</h3><p>Fast file search.</p><p>Nothing about you or your files leaves this computer.</p>").arg(QStringLiteral(SEEKLING_VERSION)));
    });
    auto *quit = menu_->addAction(QIcon::fromTheme(QStringLiteral("application-exit")), tr("Quit"), this, [this] { leaving_ = true; close(); qApp->quit(); });
    quit->setShortcut(QKeySequence::Quit);
    addAction(quit);

    auto *find = new QAction(this);
    find->setShortcuts({QKeySequence::Find, QKeySequence(Qt::CTRL | Qt::Key_L)});
    connect(find, &QAction::triggered, this, [this] { box_->setFocus(); box_->selectAll(); });
    addAction(find);
}

QString Window::said() const { return status_->text(); }
bool Window::hasTray() const { return tray_ != nullptr; }

QList<QByteArray> Window::roots() const {
    QList<QByteArray> out;
    // In base64, because a name need not be text.
    for (const QString &s : settings_.value(QStringLiteral("index/folders")).toStringList()) {
        const QByteArray p = QByteArray::fromBase64(s.toLatin1());
        if (p.startsWith('/')) out << p;
    }
    return out;
}

void Window::setRoots(const QList<QByteArray> &roots) {
    QStringList s;
    for (const QByteArray &r : roots) s << QString::fromLatin1(r.toBase64());
    settings_.setValue(QStringLiteral("index/folders"), s);
    server_.setRoots(roots);
}

void Window::begin(bool ask) {
    server_.start();
    server_.setOwn(own());
    if (roots().isEmpty() && ask) chooseFolders();
    if (!roots().isEmpty()) server_.setRoots(roots());
    if (ask && !settings_.contains(QStringLiteral("updates/on"))) {
        const auto yes = QMessageBox::question(this, tr("New versions"),
            tr("Look for a new version of Seekling once a day?\n\nSeekling would ask github.com for the number of the newest version and tell you if there is one. It sends nothing about you or your files, and downloads and installs nothing by itself.\n\nYou can change this in the menu."));
        settings_.setValue(QStringLiteral("updates/on"), yes == QMessageBox::Yes);
        updates_->setChecked(yes == QMessageBox::Yes);
    }
    hourly_.start();
    lookForNews();
    search();
}

void Window::search() {
    typing_.stop();
    again_.stop();
    fresh_ = true;
    stale_ = true;
    kept_.clear();
    kept_current_.clear();
    made_.clear();
    const auto *h = list_->header();
    // Whoever indexes a hidden folder wants to see what is in it.
    const auto chosen = roots();
    // The index has a row for `/` even then.
    if (chosen.isEmpty()) {
        stale_ = more_ = false;
        pending_ = Pending::None;
        count_ = 0;
        wrong_.clear();
        model_->show(++id_, 0);
        status();
        emit searched();
        return;
    }
    const bool all = hidden_->isChecked() || std::any_of(chosen.begin(), chosen.end(), [](const QByteArray &r) { return r.contains("/."); });
    const QString show = all ? QString() : QStringLiteral(" !path:/.");
    server_.find(++id_, SORTS[qBound(0, h->sortIndicatorSection(), int(std::size(SORTS)) - 1)], h->sortIndicatorOrder() == Qt::DescendingOrder, QString::fromLatin1(FILTERS[qMax(0, filters_->checkedId())].query) + show, box_->text());
}

void Window::refresh() {
    // A new search is about to be made anyway.
    if (typing_.isActive()) return;
    QSet<QByteArray> keep;
    const auto rows = list_->selectionModel()->selectedRows();
    if (rows.size() <= MAX_SELECTED) for (const QModelIndex &i : rows) if (const Row *r = model_->row(i.row())) keep.insert(r->path);
    const Row *c = model_->row(list_->currentIndex().row());
    const QByteArray current = c ? c->path : QByteArray();
    const int scroll = list_->verticalScrollBar()->value();
    // The same search again, so what is on screen is as good as before.
    const bool stale = stale_;
    search();
    stale_ = stale;
    fresh_ = false;
    kept_ = keep;
    kept_current_ = current;
    kept_scroll_ = scroll;
}

void Window::take(quint64 id, quint64 count, quint64 micros, bool more) {
    if (id != id_) return;
    wrong_.clear();
    count_ = count;
    micros_ = micros;
    more_ = more;
    model_->show(id, count);
    if (fresh_) list_->scrollToTop();
    else {
        list_->doItemsLayout();
        list_->verticalScrollBar()->setValue(kept_scroll_);
    }
    status();
    // Later, because opening may run an event loop.
    if (answered() && pending_ != Pending::None) QTimer::singleShot(0, this, &Window::runPending);
    emit searched();
}

// An answer to the search asked last is here. It is not the one wanted while more is being typed.
bool Window::answered() {
    if (typing_.isActive()) return false;
    stale_ = false;
    return true;
}

void Window::runPending() {
    if (pending_ == Pending::None || stale_) return;
    const bool show = pending_ == Pending::Reveal;
    pending_ = Pending::None;
    if (!model_->rowCount()) return;
    if (!list_->currentIndex().isValid()) list_->setCurrentIndex(model_->index(0, 0));
    if (show) reveal(); else open();
}

void Window::restoreSelection(int first, int last) {
    if (kept_.isEmpty() && kept_current_.isEmpty()) return;
    auto *s = list_->selectionModel();
    for (int i = first; i <= last; ++i) {
        const Row *r = model_->row(i);
        if (!r) continue;
        const QModelIndex at = model_->index(i, 0);
        if (r->path == kept_current_) { s->setCurrentIndex(at, QItemSelectionModel::NoUpdate); kept_current_.clear(); }
        if (kept_.remove(r->path)) s->select(at, QItemSelectionModel::Select | QItemSelectionModel::Rows);
    }
}

void Window::status() {
    const QLocale n;
    const bool none = roots().isEmpty();
    busy_->setVisible(scanning_);
    choose_->setVisible(none);
    if (!wrong_.isEmpty()) status_->setText(wrong_);
    else if (none) status_->setText(tr("No folders are indexed yet."));
    else {
        QString s = tr("%1 results · %2 ms").arg(n.toString(count_), n.toString(double(micros_) / 1000, 'f', 1));
        if (more_) s += tr(" · only the first 100,000 files were read");
        status_->setText(s);
    }
    QStringList notes;
    if (scanning_) notes << tr("Indexing…");
    else if (files_ && !none) notes << tr("%1 indexed").arg(n.toString(files_));
    if (!scanning_ && denied_) notes << tr("%1 folders can't be read").arg(n.toString(denied_));
    if (!scanning_ && unwatched_) notes << tr("%1 folders update only with F5").arg(n.toString(unwatched_));
    note_->setText(notes.join(QStringLiteral(" · ")));
    note_->setToolTip(unwatched_ ? tr("Linux limits how many folders a program may watch (fs.inotify.max_user_watches).") : QString());
}

void Window::complain(const QString &why) {
    // There can be names of files in it, which are no markup.
    QMessageBox m(QMessageBox::Warning, QStringLiteral("Seekling"), {}, QMessageBox::Ok, this);
    m.setTextFormat(Qt::PlainText);
    m.setText(why);
    m.exec();
}

QList<QByteArray> Window::selected() {
    const auto rows = list_->selectionModel()->selectedRows();
    if (rows.size() > MAX_SELECTED) {
        complain(tr("That is too much at once. Select up to %1 results.").arg(QLocale().toString(MAX_SELECTED)));
        return {};
    }
    QList<int> places;
    for (const QModelIndex &i : rows) places << i.row();
    std::sort(places.begin(), places.end());
    const quint64 id = id_;
    // The loop below may end because the window does.
    const QPointer<Window> self(this);
    auto missing = [&] { return std::any_of(places.begin(), places.end(), [&](int p) { return !model_->row(p); }); };
    if (missing()) {
        QEventLoop loop;
        QTimer end;
        end.setSingleShot(true);
        connect(&end, &QTimer::timeout, &loop, &QEventLoop::quit);
        connect(model_, &Model::loaded, &loop, [&] { if (!missing()) loop.quit(); });
        connect(this, &Window::searched, &loop, &QEventLoop::quit);
        for (int p : places) model_->want(p);
        end.start(3000);
        loop.exec(QEventLoop::ExcludeUserInputEvents);
        if (!self) return {};
    }
    // Rows of another search would be other files.
    if (id != id_ || missing()) {
        complain(tr("The results changed. Nothing was done."));
        return {};
    }
    QList<QByteArray> out;
    for (int p : places) out << model_->row(p)->path;
    return out;
}

void Window::act(const std::function<void(const QList<QByteArray> &)> &what) {
    const auto all = selected();
    QList<QByteArray> good;
    for (const QByteArray &p : all) if (!usable(p).isEmpty() && there(p)) good << p;
    if (good.size() < all.size()) {
        complain(tr("%n of them no longer exist, or have names that are not valid text. Nothing was done.", nullptr, int(all.size() - good.size())));
        return;
    }
    if (!good.isEmpty()) what(good);
}

void Window::open() {
    act([this](const QList<QByteArray> &paths) {
        if (paths.size() > 10 && QMessageBox::question(this, tr("Open"), tr("Open %1 files?").arg(paths.size())) != QMessageBox::Yes) return;
        used();
        int failed = 0;
        QList<QByteArray> opened;
        for (const QByteArray &p : paths) {
            if (QDesktopServices::openUrl(QUrl::fromLocalFile(usable(p)))) opened << p; else ++failed;
        }
        if (counting_->isChecked() && !opened.isEmpty()) server_.opened(opened);
        if (failed) complain(tr("%1 could not be opened.").arg(failed));
    });
}

void Window::reveal() {
    act([this](const QList<QByteArray> &paths) {
        used();
        QStringList urls;
        for (const QByteArray &p : paths) urls << QString::fromLatin1(QUrl::fromLocalFile(usable(p)).toEncoded());
        auto m = QDBusMessage::createMethodCall(QStringLiteral("org.freedesktop.FileManager1"), QStringLiteral("/org/freedesktop/FileManager1"), QStringLiteral("org.freedesktop.FileManager1"), QStringLiteral("ShowItems"));
        m << urls << QString();
        auto *w = new QDBusPendingCallWatcher(QDBusConnection::sessionBus().asyncCall(m, 10000), this);
        const QString folder = usable(folderOf(paths[0]));
        connect(w, &QDBusPendingCallWatcher::finished, this, [w, folder] {
            w->deleteLater();
            // Not every file manager can select a file.
            if (w->isError()) QDesktopServices::openUrl(QUrl::fromLocalFile(folder));
        });
    });
}

void Window::copy(bool cut) {
    act([this, cut](const QList<QByteArray> &paths) { used(); QApplication::clipboard()->setMimeData(mimeOf(paths, cut)); });
}
void Window::copyPaths() {
    act([this](const QList<QByteArray> &paths) {
        used();
        QStringList s;
        for (const QByteArray &p : paths) s << usable(p);
        QApplication::clipboard()->setText(s.join(u'\n'));
    });
}

void Window::trash() {
    act([this](const QList<QByteArray> &paths) {
        if (paths.contains("/")) { complain(tr("The whole computer can't be moved to the trash.")); return; }
        const QString what = paths.size() == 1 ? shown(paths[0]) : tr("%1 files and folders").arg(paths.size());
        QMessageBox ask(QMessageBox::Question, tr("Move to trash"), tr("Move this to the trash?"), QMessageBox::Cancel, this);
        ask.setTextFormat(Qt::PlainText);
        ask.setInformativeText(what);
        auto *yes = ask.addButton(tr("Move to trash"), QMessageBox::AcceptRole);
        ask.setDefaultButton(yes);
        ask.exec();
        if (ask.clickedButton() != yes) return;
        QStringList failed;
        for (const QByteArray &p : paths) {
            // Something inside a folder that is gone already went with it.
            if (there(p) && !QFile::moveToTrash(usable(p))) failed << shown(p);
        }
        if (!failed.isEmpty()) complain(tr("Not moved to the trash:\n%1").arg(failed.mid(0, 10).join(u'\n')));
    });
}

void Window::rename() {
    act([this](const QList<QByteArray> &paths) {
        if (paths.size() != 1) return;
        const QString was = usable(nameOf(paths[0]).prepend('/')).mid(1);
        bool ok = false;
        const QString name = QInputDialog::getText(this, tr("Rename"), tr("New name:"), QLineEdit::Normal, was, &ok);
        if (!ok || name == was) return;
        if (const QString why = renameTo(paths[0], name); !why.isEmpty()) { complain(why); return; }
        const QByteArray up = folderOf(paths[0]);
        server_.moved(paths[0], (up == "/" ? up : up + '/') + QFile::encodeName(name));
    });
}

void Window::menuAt(const QPoint &at) {
    if (list_->indexAt(at).isValid()) row_menu_->popup(list_->viewport()->mapToGlobal(at));
}

void Window::chooseFolders() {
    QDialog d(this);
    d.setWindowTitle(tr("Indexed folders"));
    d.resize(520, 340);
    auto *all = new QVBoxLayout(&d);
    auto *say = new QLabel(tr("Seekling lists the names, sizes and dates in these folders and everything below them. Only you can read the list."));
    say->setWordWrap(true);
    all->addWidget(say);
    auto *list = new QListWidget;
    list->setAccessibleName(tr("Indexed folders"));
    auto put = [list](const QByteArray &p) {
        for (int i = 0; i < list->count(); ++i) if (list->item(i)->data(Qt::UserRole).toByteArray() == p) return;
        auto *i = new QListWidgetItem(QIcon::fromTheme(QStringLiteral("folder")), shown(p), list);
        i->setData(Qt::UserRole, p);
    };
    for (const QByteArray &p : roots()) put(p);
    if (list->count() == 0) put(QFile::encodeName(QDir::homePath()));
    all->addWidget(list);
    auto *row = new QHBoxLayout;
    auto *more = new QPushButton(QIcon::fromTheme(QStringLiteral("list-add")), tr("Add folder…"));
    auto *whole = new QPushButton(tr("Whole computer"));
    auto *less = new QPushButton(QIcon::fromTheme(QStringLiteral("list-remove")), tr("Remove"));
    row->addWidget(more);
    row->addWidget(whole);
    row->addWidget(less);
    row->addStretch();
    all->addLayout(row);
    connect(more, &QPushButton::clicked, &d, [&] {
        const QString p = QFileDialog::getExistingDirectory(&d, tr("Add folder"), QDir::homePath());
        if (!p.isEmpty()) put(QFile::encodeName(p));
    });
    connect(whole, &QPushButton::clicked, &d, [&] { list->clear(); put("/"); });
    connect(less, &QPushButton::clicked, &d, [&] { qDeleteAll(list->selectedItems()); });
    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Ok | QDialogButtonBox::Cancel);
    connect(buttons, &QDialogButtonBox::accepted, &d, &QDialog::accept);
    connect(buttons, &QDialogButtonBox::rejected, &d, &QDialog::reject);
    all->addWidget(buttons);
    if (d.exec() != QDialog::Accepted) return;
    QList<QByteArray> chosen;
    for (int i = 0; i < list->count(); ++i) chosen << list->item(i)->data(Qt::UserRole).toByteArray();
    setRoots(chosen);
    search();
}

void Window::help() {
    QMessageBox m(QMessageBox::NoIcon, tr("Search help"), {}, QMessageBox::Close, this);
    m.setTextFormat(Qt::RichText);
    m.setText(tr("<table cellpadding=4>"
        "<tr><td><code>annual report</code></td><td>names with both words</td></tr>"
        "<tr><td><code>\"annual report\"</code></td><td>names with exactly this text</td></tr>"
        "<tr><td><code>*.zip</code>, <code>img_??.png</code></td><td>wildcards for the whole name</td></tr>"
        "<tr><td><code>a | b</code>, <code>!tmp</code></td><td>either, or everything without it</td></tr>"
        "<tr><td><code>ext:pdf;docx</code></td><td>kinds of files</td></tr>"
        "<tr><td><code>infolder:Projects</code></td><td>below a folder</td></tr>"
        "<tr><td><code>size:&gt;1gb</code>, <code>dm:today</code></td><td>size and date of the last change</td></tr>"
        "<tr><td><code>dupe:</code></td><td>files that share their name</td></tr>"
        "<tr><td><code>ext:pdf content:\"to do\"</code></td><td>text inside files</td></tr>"
        "<tr><td><code>runcount:&gt;5</code></td><td>files opened from here more than five times</td></tr>"
        "<tr><td><code>work:=infolder:Projects !tmp</code></td><td>makes <code>work:</code> a filter of your own; Ctrl+D saves it</td></tr>"
        "<tr><td><code>regex:^main.*\\.md$</code></td><td>regular expressions</td></tr></table>"
        "<p><a href=\"https://github.com/PavluntiyJ/seekling/blob/main/docs/QUERY.md\">The whole search guide</a></p>"));
    m.exec();
}

QStringList Window::own() const { return settings_.value(QStringLiteral("filters/own")).toStringList(); }

void Window::used() {
    const QString t = box_->text().trimmed();
    if (t.isEmpty()) return;
    recent_.removeAll(t);
    recent_.prepend(t);
    if (recent_.size() > MAX_RECENT) recent_.removeLast();
}

void Window::insert(const QString &text) {
    box_->setText(text);
    box_->setFocus();
    box_->setCursorPosition(int(text.size()));
}

void Window::keepFilter(const QString &name, const QString &query) {
    QStringList list = own();
    for (int i = 0; i + 1 < list.size(); i += 2) if (list[i] == name) { list.remove(i, 2); break; }
    if (!query.isEmpty()) {
        if (list.size() >= MAX_OWN * 2) { complain(tr("There are already %1 filters. Remove one first.").arg(MAX_OWN)); return; }
        list << name << query;
    }
    settings_.setValue(QStringLiteral("filters/own"), list);
    server_.setOwn(list);
    insert(query.isEmpty() ? QString() : name + QStringLiteral(": "));
}

void Window::fillSearches() {
    searches_->clear();
    const QString text = box_->text().trimmed();
    const QStringList saved = settings_.value(QStringLiteral("searches/saved")).toStringList(), mine = own();
    // Known only once the search for this very text was answered.
    const QString name = typing_.isActive() ? QString() : made_, query = made_query_;
    if (!name.isEmpty()) searches_->addAction(query.isEmpty() ? tr("Remove the filter %1:").arg(name) : tr("Save the filter %1:").arg(name), this, [this, name, query] { keepFilter(name, query); });
    else if (!text.isEmpty()) {
        const bool known = saved.contains(text);
        auto *a = searches_->addAction(known ? tr("Forget this search") : tr("Save this search"), this, [this, text, known, saved] {
            QStringList list = saved;
            if (known) list.removeAll(text); else list << text;
            settings_.setValue(QStringLiteral("searches/saved"), list);
        });
        a->setEnabled(known || saved.size() < MAX_SAVED);
    } else if (saved.isEmpty() && mine.isEmpty() && recent_.isEmpty()) searches_->addAction(tr("No searches yet"))->setEnabled(false);
    searches_->addSeparator();
    for (int i = 0; i + 1 < mine.size(); i += 2) {
        const QString put = (mine[i] + QStringLiteral(": ") + (name.isEmpty() ? text : QString()));
        searches_->addAction(brief(mine[i] + QStringLiteral(":   ") + mine[i + 1]), this, [this, put] { insert(put); });
    }
    searches_->addSeparator();
    for (const QString &s : saved) searches_->addAction(brief(s), this, [this, s] { insert(s); });
    searches_->addSeparator();
    for (const QString &s : recent_) searches_->addAction(brief(s), this, [this, s] { insert(s); });
}

void Window::setUpdates(bool on) {
    settings_.setValue(QStringLiteral("updates/on"), on);
    // Not asked again if that was done today: once a day holds here too.
    if (!on) news_bar_->hide();
    lookForNews();
}

void Window::lookForNews() {
    const qint64 today = QDate::currentDate().toJulianDay();
    if (!due(settings_.value(QStringLiteral("updates/on"), false).toBool(), settings_.value(QStringLiteral("updates/checked")).toLongLong(), today)) return;
    // The day counts as done before anybody is asked, whatever comes back.
    settings_.setValue(QStringLiteral("updates/checked"), today);
    settings_.sync();
    news_.look();
}

void Window::banner(const QString &version) {
    news_text_->setText(tr("Seekling %1 is available. You have %2.").arg(version, QStringLiteral(SEEKLING_VERSION)));
    news_bar_->show();
}

void Window::setTray(bool on) {
    settings_.setValue(QStringLiteral("window/tray"), on);
    if (on == hasTray()) return;
    if (!on) {
        // The icon doesn't own its menu.
        delete tray_->contextMenu();
        delete tray_;
        tray_ = nullptr;
        return;
    }
    tray_ = new QSystemTrayIcon(qApp->windowIcon(), this);
    tray_->setToolTip(QStringLiteral("Seekling"));
    auto *m = new QMenu(this);
    m->addAction(tr("Show Seekling"), this, [this] { present({}); });
    m->addAction(tr("Quit"), this, [this] { leaving_ = true; close(); qApp->quit(); });
    tray_->setContextMenu(m);
    connect(tray_, &QSystemTrayIcon::activated, this, [this](QSystemTrayIcon::ActivationReason r) {
        if (r != QSystemTrayIcon::Trigger) return;
        if (isVisible() && isActiveWindow()) hide(); else present({});
    });
    tray_->show();
}

void Window::present(const QByteArray &token) {
    // Wayland lets a window come to the front only with the token of the click that asked for it.
    if (!token.isEmpty()) qputenv("XDG_ACTIVATION_TOKEN", token);
    if (isMinimized()) showNormal();
    show();
    raise();
    activateWindow();
    box_->setFocus();
    box_->selectAll();
}

void Window::closeEvent(QCloseEvent *e) {
    settings_.setValue(QStringLiteral("window/geometry"), saveGeometry());
    settings_.setValue(QStringLiteral("window/columns"), list_->header()->saveState());
    settings_.sync();
    e->accept();
    if (!leaving_ && hasTray()) return;
    qApp->quit();
}

bool Window::eventFilter(QObject *o, QEvent *e) {
    if (e->type() == QEvent::KeyPress) {
        const auto *k = static_cast<QKeyEvent *>(e);
        const bool enter = k->key() == Qt::Key_Return || k->key() == Qt::Key_Enter;
        if (o == box_) {
            if (k->key() == Qt::Key_Down || k->key() == Qt::Key_PageDown) {
                list_->setFocus();
                if (!list_->currentIndex().isValid() && model_->rowCount()) list_->setCurrentIndex(model_->index(0, 0));
                return true;
            }
            // Only the results for this text, never those of the one before.
            if (enter && stale_) {
                pending_ = k->modifiers() & Qt::ControlModifier ? Pending::Reveal : Pending::Open;
                return true;
            }
            if (enter && model_->rowCount()) {
                if (!list_->currentIndex().isValid()) list_->setCurrentIndex(model_->index(0, 0));
                if (k->modifiers() & Qt::ControlModifier) reveal(); else open();
                return true;
            }
            if (k->key() == Qt::Key_Escape) pending_ = Pending::None;
            if (k->key() == Qt::Key_Escape && !box_->text().isEmpty()) { box_->clear(); return true; }
        } else if (o == list_) {
            if (k->key() == Qt::Key_Escape) { pending_ = Pending::None; box_->setFocus(); return true; }
            if (k->key() == Qt::Key_Up && k->modifiers() == Qt::NoModifier && list_->currentIndex().row() <= 0) { box_->setFocus(); return true; }
        }
    }
    return QMainWindow::eventFilter(o, e);
}
