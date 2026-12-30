// Drives the real window and the real `sf`, whose path is in SEEKLING_SF, on files in a temporary folder.
#include "files.h"
#include "window.h"
#include <QApplication>
#include <QClipboard>
#include <QDesktopServices>
#include <QHeaderView>
#include <QLineEdit>
#include <QMessageBox>
#include <QMenu>
#include <QNetworkReply>
#include <QPushButton>
#include <QTcpServer>
#include <QTcpSocket>
#include <QTemporaryDir>
#include <QTreeView>
#include <QtTest>
#include <signal.h>
#include <sys/stat.h>

static void put(const QByteArray &path, const QByteArray &what = "x") {
    FILE *f = std::fopen(path.constData(), "wb");
    QVERIFY(f);
    std::fwrite(what.constData(), 1, size_t(what.size()), f);
    std::fclose(f);
}

// Takes the files that would be opened, so that no program starts.
class Opener : public QObject {
    Q_OBJECT
public:
    QList<QUrl> got;
public slots:
    void take(const QUrl &u) { got << u; }
};

// Holds `sf` still while this lives, so that a search has no answer until it is let go.
class Held {
    pid_t pid_ = 0;
public:
    Held() {
        QFile f(QStringLiteral("/proc/thread-self/children"));
        if (f.open(QIODevice::ReadOnly)) pid_ = pid_t(f.readAll().simplified().split(' ')[0].toInt());
        if (pid_ > 0) ::kill(pid_, SIGSTOP);
    }
    ~Held() { go(); }
    bool held() const { return pid_ > 0; }
    void go() {
        if (pid_ > 0) ::kill(pid_, SIGCONT);
        pid_ = 0;
    }
};

class WindowTests : public QObject {
    Q_OBJECT
    QTemporaryDir tmp_;
    QByteArray top_;
    Window *w_ = nullptr;

    QStringList names() {
        QStringList s;
        for (int i = 0; i < w_->model()->rowCount(); ++i) {
            // The list may be made anew while this waits, and then the row has to be asked for again.
            [&] { QTRY_VERIFY((w_->model()->want(i), i >= w_->model()->rowCount() || w_->model()->row(i))); }();
            s << w_->model()->index(i, 0).data().toString();
        }
        return s;
    }
    void type(const QString &t) {
        QSignalSpy done(w_, &Window::searched);
        w_->box()->setText(t);
        QTRY_VERIFY(done.count() > 0);
    }

    // Chooses from a menu, by the start of the entry's text.
    void choose(QMenu *m, const QString &start) {
        emit m->aboutToShow();
        for (QAction *a : m->actions()) if (a->text().startsWith(start)) { a->trigger(); return; }
        QFAIL(qPrintable(QStringLiteral("not in the menu: ") + start));
    }
    QMenu *searches() { return w_->findChild<QMenu *>(QStringLiteral("searches")); }
    QMenu *gear() {
        for (QMenu *m : w_->findChildren<QMenu *>()) for (QAction *a : m->actions()) if (a->text() == QStringLiteral("Count what I open")) return m;
        return nullptr;
    }

private slots:
    void initTestCase() {
        QVERIFY(qEnvironmentVariableIsSet("SEEKLING_SF"));
        top_ = QFile::encodeName(tmp_.path()) + "/tree";
        QVERIFY(::mkdir(top_.constData(), 0700) == 0);
        QVERIFY(::mkdir((top_ + "/.cache").constData(), 0700) == 0);
        put(top_ + "/.cache/secret.txt");
        put(top_ + "/small.txt", "needle");
        put(top_ + "/large.txt", QByteArray(5000, 'x'));
        put(top_ + "/tab\there.pdf");
        put(top_ + "/bad\xff.bin");
        put(top_ + "/<b>bold.txt");
        w_ = new Window(qEnvironmentVariable("SEEKLING_SF"), tmp_.path());
        w_->show();
        w_->setRoots({top_});
        w_->begin(false);
        QTRY_COMPARE(w_->roots().size(), 1);
        QTRY_VERIFY(w_->model()->rowCount() > 0);
    }
    void cleanupTestCase() { delete w_; }

    void fieldsSurviveThePipe() {
        const QByteArray f = "a\tb\nc\\t\xff";
        QCOMPARE(fieldsOf(escaped(f) + "\t\tlast"), (QList<QByteArray>{f, "", "last"}));
        QCOMPARE(fieldsOf("").size(), 1);
    }
    void onlyNewerVersionsAreNews() {
        auto tag = [](const char *t) { return newerRelease(QByteArray("{\"tag_name\":\"") + t + "\"}", QStringLiteral("0.2.1")); };
        QCOMPARE(tag("v0.3.0"), QStringLiteral("0.3.0"));
        QCOMPARE(tag("0.2.10"), QStringLiteral("0.2.10"));
        for (const char *t : {"v0.2.1", "v0.2.0", "v0.3", "v0.3.0-beta", "v9.9.9.9", "", "v0.3.123456"}) QCOMPARE(tag(t), QString());
        for (const char *t : {"", "[]", "{\"tag_name\":5}", "{\"tag_name\":\"v9.9.9"}) QCOMPARE(newerRelease(t, QStringLiteral("0.2.1")), QString());
        QVERIFY(!due(false, 0, 5) && due(true, 0, 5) && !due(true, 5, 5) && due(true, 6, 5));
    }
    void onlyAnAddressThatIsNotFoundIsAskedForAgainToday() {
        QVERIFY(unasked(QNetworkReply::HostNotFoundError));
        for (int e : {QNetworkReply::NoError, QNetworkReply::ConnectionRefusedError, QNetworkReply::TimeoutError, QNetworkReply::ServiceUnavailableError}) QVERIFY(!unasked(e));
        // A server of our own on this computer.
        QTcpServer here;
        QVERIFY(here.listen(QHostAddress::LocalHost));
        int asked = 0;
        connect(&here, &QTcpServer::newConnection, &here, [&] {
            QTcpSocket *s = here.nextPendingConnection();
            ++asked;
            connect(s, &QTcpSocket::readyRead, s, [s] {
                s->write("HTTP/1.1 503 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                s->disconnectFromHost();
            });
        });
        News n;
        n.page = QUrl(QStringLiteral("http://127.0.0.1:%1/").arg(here.serverPort()));
        QSignalSpy answered(&n, &News::answered), unreached(&n, &News::unreached);
        n.look();
        QTRY_COMPARE(asked, 1);
        QTest::qWait(300);
        QCOMPARE(answered.count() + unreached.count(), 0);
        here.close();
        n.look();
        QTest::qWait(300);
        QCOMPARE(answered.count() + unreached.count(), 0);
    }
    void findsAndSorts() {
        type(QStringLiteral("ext:txt !bold"));
        QCOMPARE(names(), (QStringList{"large.txt", "small.txt"}));
        type(QStringLiteral("content:needle"));
        QCOMPARE(names(), QStringList{"small.txt"});
        type(QStringLiteral("<"));
        QCOMPARE(w_->model()->rowCount(), 0);
        QVERIFY(!w_->said().contains(QStringLiteral("results")));
        type(QStringLiteral("ext:txt !bold"));
        // A click on the heading: the largest first, then the smallest.
        auto *h = w_->list()->header();
        for (const char *first : {"large.txt", "small.txt"}) {
            QSignalSpy done(w_, &Window::searched);
            QTest::mouseClick(h->viewport(), Qt::LeftButton, {}, QPoint(h->sectionViewportPosition(Model::Size) + 20, h->height() / 2));
            QTRY_VERIFY(done.count() > 0);
            QCOMPARE(names()[0], QString::fromLatin1(first));
        }
        QTest::mouseClick(h->viewport(), Qt::LeftButton, {}, QPoint(h->sectionViewportPosition(Model::Name) + 20, h->height() / 2));
    }
    void hiddenFilesAreLeftOut() {
        type(QStringLiteral("secret"));
        QCOMPARE(names(), QStringList{});
        QSignalSpy done(w_, &Window::searched);
        QAction *a = nullptr;
        for (QAction *x : w_->actions()) if (x->text() == QStringLiteral("Show hidden files")) a = x;
        QVERIFY(a);
        a->trigger();
        QTRY_VERIFY(done.count() > 0);
        QCOMPARE(names(), QStringList{"secret.txt"});
        a->trigger();
    }
    void newFilesAppearAndTheSelectionStays() {
        type(QStringLiteral("ext:txt !bold"));
        QCOMPARE(names().size(), 2);
        w_->list()->setCurrentIndex(w_->model()->index(1, 0));
        QCOMPARE(w_->selected(), QList<QByteArray>{top_ + "/small.txt"});
        put(top_ + "/apple.txt");
        QTRY_COMPARE(w_->model()->rowCount(), 3);
        QCOMPARE(names(), (QStringList{"apple.txt", "large.txt", "small.txt"}));
        QTRY_COMPARE(w_->selected(), QList<QByteArray>{top_ + "/small.txt"});
    }
    void rowsNeverShownCanBeSelected() {
        for (int i = 0; i < 600; ++i) put(top_ + "/many" + QByteArray::number(1000 + i) + ".dat");
        type(QStringLiteral("ext:dat"));
        QTRY_COMPARE(w_->model()->rowCount(), 600);
        QTest::qWait(400);
        w_->list()->selectAll();
        const auto all = w_->selected();
        QCOMPARE(all.size(), 600);
        QCOMPARE(all.last(), top_ + "/many1599.dat");
    }
    void copies() {
        type(QStringLiteral("large"));
        QCOMPARE(names().size(), 1);
        w_->list()->selectAll();
        w_->list()->setFocus();
        for (QAction *a : w_->list()->actions()) if (a->shortcut() == QKeySequence(QKeySequence::Copy)) a->trigger();
        const auto *m = QApplication::clipboard()->mimeData();
        QCOMPARE(m->urls(), QList<QUrl>{QUrl::fromLocalFile(QFile::decodeName(top_ + "/large.txt"))});
        QCOMPARE(m->data(QStringLiteral("application/x-kde-cutselection")), QByteArray("0"));
    }
    void namesAreShownSafely() {
        type(QStringLiteral("tab"));
        QCOMPARE(names(), QStringList{QStringLiteral("tab\uFFFDhere.pdf")});
        QCOMPARE(w_->model()->row(0)->path, top_ + "/tab\there.pdf");
        type(QStringLiteral("bold"));
        QCOMPARE(names().size(), 1);
        const QString tip = w_->model()->index(0, 0).data(Qt::ToolTipRole).toString();
        QVERIFY(tip.startsWith(QStringLiteral("<p")) && tip.contains(QStringLiteral("&lt;b&gt;")));
        QCOMPARE(usable(top_ + "/bad\xff.bin"), QString());
        QCOMPARE(usable("relative"), QString());
        QCOMPARE(shown("a\u202Etxt.exe"), QStringLiteral("a\uFFFDtxt.exe"));
    }
    void renamingNeverReplaces() {
        put(top_ + "/one", "1");
        put(top_ + "/two", "2");
        QVERIFY(!renameTo(top_ + "/one", QStringLiteral("two")).isEmpty());
        for (const char *bad : {"", ".", "..", "../x", "a/b"}) QVERIFY(!renameTo(top_ + "/one", QString::fromLatin1(bad)).isEmpty());
        QVERIFY(there(top_ + "/one"));
        QCOMPARE(renameTo(top_ + "/one", QStringLiteral("три")), QString());
        QVERIFY(there(top_ + "/три") && !there(top_ + "/one"));
    }
    void openedFilesAreCounted() {
        Opener o;
        QDesktopServices::setUrlHandler(QStringLiteral("file"), &o, "take");
        auto open = [&](const QString &t) {
            type(t);
            QCOMPARE(names().size(), 1);
            const auto before = o.got.size();
            QTest::keyClick(w_->box(), Qt::Key_Return);
            QTRY_COMPARE(o.got.size(), before + 1);
        };
        open(QStringLiteral("small.txt"));
        open(QStringLiteral("large.txt"));
        open(QStringLiteral("large.txt"));
        QCOMPARE(o.got.last(), QUrl::fromLocalFile(QFile::decodeName(top_ + "/large.txt")));
        type(QStringLiteral("runcount:"));
        QCOMPARE(names(), (QStringList{"large.txt", "small.txt"}));
        QCOMPARE(w_->model()->row(0)->opened, 2u);
        type(QStringLiteral("runcount:>1"));
        QCOMPARE(names(), QStringList{"large.txt"});
        // The column, and the most opened first.
        QVERIFY(w_->list()->isColumnHidden(Model::Opened));
        choose(gear(), QStringLiteral("Times Opened"));
        QVERIFY(!w_->list()->isColumnHidden(Model::Opened));
        type(QStringLiteral("small.txt | large.txt | apple"));
        auto *h = w_->list()->header();
        QSignalSpy done(w_, &Window::searched);
        QTest::mouseClick(h->viewport(), Qt::LeftButton, {}, QPoint(h->sectionViewportPosition(Model::Opened) + 10, h->height() / 2));
        QTRY_VERIFY(done.count() > 0);
        QCOMPARE(names(), (QStringList{"large.txt", "small.txt", "apple.txt"}));
        QCOMPARE(w_->model()->index(0, Model::Opened).data().toString(), QStringLiteral("2"));
        choose(gear(), QStringLiteral("Times Opened"));
        QCOMPARE(h->sortIndicatorSection(), int(Model::Name));
        // The counts are on the disk, for nobody else to read.
        const QByteArray file = QFile::encodeName(tmp_.path() + QStringLiteral("/runs.txt"));
        struct stat st;
        QTRY_VERIFY(::stat(file.constData(), &st) == 0);
        QCOMPARE(int(st.st_mode & 0777), 0600);
        choose(gear(), QStringLiteral("Count what"));
        open(QStringLiteral("apple.txt"));
        type(QStringLiteral("runcount:"));
        QCOMPARE(names().size(), 2);
        choose(gear(), QStringLiteral("Count what"));
        choose(gear(), QStringLiteral("Forget what"));
        QTRY_COMPARE(w_->model()->rowCount(), 0);
        QDesktopServices::unsetUrlHandler(QStringLiteral("file"));
    }
    void searchesAndFiltersAreKept() {
        type(QStringLiteral("large"));
        choose(searches(), QStringLiteral("Save this search"));
        type(QStringLiteral("Txts:=ext:txt !bold"));
        QVERIFY(w_->said().contains(QStringLiteral("txts:")));
        {
            QSignalSpy done(w_, &Window::searched);
            choose(searches(), QStringLiteral("Save the filter txts:"));
            QTRY_VERIFY(done.count() > 0);
        }
        QCOMPARE(w_->box()->text(), QStringLiteral("txts: "));
        QCOMPARE(names(), (QStringList{"apple.txt", "large.txt", "small.txt"}));
        type(QStringLiteral("!txts: apple"));
        QCOMPARE(names().size(), 0);
        choose(searches(), QStringLiteral("large"));
        QTRY_COMPARE(names(), QStringList{"large.txt"});
        choose(searches(), QStringLiteral("txts:"));
        QCOMPARE(w_->box()->text(), QStringLiteral("txts: large"));
        type(QStringLiteral("large"));
        choose(searches(), QStringLiteral("Forget this search"));
        type(QStringLiteral("txts:="));
        choose(searches(), QStringLiteral("Remove the filter txts:"));
        type(QStringLiteral("txts:"));
        QCOMPARE(names().size(), 0);
        // What was opened above is recent.
        choose(searches(), QStringLiteral("apple.txt"));
        QTRY_COMPARE(names(), QStringList{"apple.txt"});
    }
    void enterWaitsForTheAnswer() {
        Opener o;
        QDesktopServices::setUrlHandler(QStringLiteral("file"), &o, "take");
        const QUrl small = QUrl::fromLocalFile(QFile::decodeName(top_ + "/small.txt"));
        // Enter after the search was asked for, and then while the typing has not stopped yet.
        for (const bool asked : {true, false}) {
            type(QStringLiteral("large"));
            QCOMPARE(names(), QStringList{"large.txt"});
            QSignalSpy done(w_, &Window::searched);
            {
                Held sf;
                QVERIFY(sf.held());
                // An answer to what was typed before may still come.
                if (!asked) w_->box()->setText(QStringLiteral("large.t"));
                w_->box()->setText(QStringLiteral("content:needle"));
                if (asked) QTest::qWait(600);
                QTest::keyClick(w_->box(), Qt::Key_Return);
                QCOMPARE(done.count(), 0);
                QCOMPARE(o.got, QList<QUrl>{});
            }
            QTRY_COMPARE(o.got, QList<QUrl>{small});
            QTest::qWait(600);
            QCOMPARE(o.got, QList<QUrl>{small});
            o.got.clear();
        }
        QDesktopServices::unsetUrlHandler(QStringLiteral("file"));
    }
    void aWaitingEnterIsDropped() {
        Opener o;
        QDesktopServices::setUrlHandler(QStringLiteral("file"), &o, "take");
        // By typing on, by Escape, by a filter button, and by there being nothing to find.
        for (const char *then : {"type", "escape", "filter", "nothing"}) {
            type(QStringLiteral("large"));
            QCOMPARE(names(), QStringList{"large.txt"});
            QSignalSpy done(w_, &Window::searched);
            {
                Held sf;
                QVERIFY(sf.held());
                w_->box()->setText(qstrcmp(then, "nothing") ? QStringLiteral("content:needle") : QStringLiteral("content:no-such-text"));
                QTest::qWait(600);
                QTest::keyClick(w_->box(), Qt::Key_Return);
                if (!qstrcmp(then, "type")) w_->box()->setText(QStringLiteral("content:needle small"));
                if (!qstrcmp(then, "escape")) QTest::keyClick(w_->box(), Qt::Key_Escape);
                if (!qstrcmp(then, "filter")) QTest::keyClick(w_, Qt::Key_1, Qt::ControlModifier);
                QTest::qWait(600);
            }
            QTRY_VERIFY(done.count() > 0);
            QTest::qWait(600);
            QCOMPARE(o.got, QList<QUrl>{});
        }
        QDesktopServices::unsetUrlHandler(QStringLiteral("file"));
    }
    void manyLongPathsAreCounted() {
        QTemporaryDir dir;
        Server s(qEnvironmentVariable("SEEKLING_SF"), dir.filePath(QStringLiteral("index.sfidx")));
        QSignalSpy restarted(&s, &Server::restarted), found(&s, &Server::found);
        s.start();
        QList<QByteArray> paths;
        // Together more than the 1 MiB that one line may have.
        for (int i = 0; i < 1500; ++i) paths << "/nowhere/" + QByteArray(900, '\t') + QByteArray::number(i);
        s.opened(paths);
        s.find(1, "name", false, QString(), QString());
        QTRY_COMPARE(found.count(), 1);
        QFile runs(dir.filePath(QStringLiteral("runs.txt")));
        QVERIFY(runs.open(QIODevice::ReadOnly));
        QCOMPARE(runs.readAll().count('\n'), paths.size());
        QCOMPARE(restarted.count(), 0);
    }
    void manyFoldersAndFiltersFitInALine() {
        QTemporaryDir dir;
        Server s(qEnvironmentVariable("SEEKLING_SF"), dir.filePath(QStringLiteral("index.sfidx")));
        QSignalSpy restarted(&s, &Server::restarted), found(&s, &Server::found);
        s.start();
        QStringList own;
        for (int i = 0; i < 50; ++i) own << QStringLiteral("f%1").arg(i) << QString(50000, u'x');
        s.setOwn(own);
        QList<QByteArray> roots;
        for (int i = 0; i < 1000; ++i) roots << "/nowhere/" + QByteArray(3000, 'x') + QByteArray::number(i);
        s.setRoots(roots);
        s.find(1, "name", false, QString(), QString());
        QTRY_COMPARE(found.count(), 1);
        QCOMPARE(restarted.count(), 0);
    }
    void aSearchInFilesEndsWhileOthersChange() {
        QTemporaryDir dir, data;
        const QByteArray top = QFile::encodeName(dir.path());
        // Big enough to take a while, and with nothing on the disk.
        for (int i = 0; i < 32; ++i) {
            const QByteArray p = top + "/big" + QByteArray::number(i) + ".bin";
            put(p);
            QVERIFY(::truncate(p.constData(), 2LL << 30) == 0);
        }
        put(top + "/hit.txt", "needle");
        Server s(qEnvironmentVariable("SEEKLING_SF"), data.filePath(QStringLiteral("index.sfidx")));
        QSignalSpy state(&s, &Server::state), changed(&s, &Server::changed), found(&s, &Server::found);
        s.start();
        s.setRoots({top});
        QTRY_VERIFY(!state.isEmpty() && !state.last()[0].toBool());
        QTimer churn;
        int n = 0;
        connect(&churn, &QTimer::timeout, this, [&] { put(top + "/log", QByteArray::number(++n)); });
        churn.start(20);
        const auto before = changed.count();
        s.find(1, "name", false, QString(), QStringLiteral("content:needle"));
        QTRY_COMPARE_WITH_TIMEOUT(found.count(), 1, 30000);
        QCOMPARE(found[0][1].toInt(), 1);
        // Otherwise this shows nothing.
        QVERIFY(changed.count() > before);
    }
    void namesInComplaintsAreNoMarkup() {
        bool plain = false;
        QTimer::singleShot(0, this, [&] {
            if (auto *m = qobject_cast<QMessageBox *>(QApplication::activeModalWidget())) {
                plain = m->textFormat() == Qt::PlainText;
                m->reject();
            }
        });
        QVERIFY(QMetaObject::invokeMethod(w_, "complain", Q_ARG(QString, QStringLiteral("<b>x</b>"))));
        QVERIFY(plain);
    }
    void theOrderIsRememberedForTheNextClick() {
        QTemporaryDir dir;
        auto click = [](Window &w) {
            auto *h = w.list()->header();
            QTest::mouseClick(h->viewport(), Qt::LeftButton, {}, QPoint(h->sectionViewportPosition(Model::Size) + 20, h->height() / 2));
            return h->sortIndicatorOrder();
        };
        {
            Window w(qEnvironmentVariable("SEEKLING_SF"), dir.path());
            w.show();
            QCOMPARE(click(w), Qt::DescendingOrder);
            w.hide();
            QSettings(dir.filePath(QStringLiteral("settings.ini")), QSettings::IniFormat).setValue(QStringLiteral("window/columns"), w.list()->header()->saveState());
        }
        Window w(qEnvironmentVariable("SEEKLING_SF"), dir.path());
        w.show();
        QCOMPARE(click(w), Qt::AscendingOrder);
        struct stat st;
        QVERIFY(::stat(QFile::encodeName(dir.filePath(QStringLiteral("settings.ini"))).constData(), &st) == 0);
        QCOMPARE(int(st.st_mode & 0777), 0600);
    }
    void withoutFoldersThereIsAButton() {
        QTemporaryDir dir;
        Window w(qEnvironmentVariable("SEEKLING_SF"), dir.path());
        auto button = [&] {
            for (auto *b : w.findChildren<QPushButton *>()) if (b->text() == QStringLiteral("Choose folders…")) return b;
            return static_cast<QPushButton *>(nullptr);
        };
        w.show();
        w.begin(false);
        // Long enough for the answer of `sf`, which has a row for `/`.
        QTest::qWait(700);
        QCOMPARE(w.model()->rowCount(), 0);
        QVERIFY(button() && button()->isVisible());
        QVERIFY(!w.said().contains(QStringLiteral("indexed ·")) && w.said().contains(QStringLiteral("No folders")));
        const QString to = qEnvironmentVariable("SEEKLING_PICTURE");
        if (!to.isEmpty()) QVERIFY(w.grab().save(to + QStringLiteral(".empty.png")));
        w.setRoots({top_});
        QTRY_VERIFY(w.model()->rowCount() > 1);
        QVERIFY(!button()->isVisible());
        w.setRoots({});
        QTRY_COMPARE(w.model()->rowCount(), 0);
        QTRY_VERIFY(button()->isVisible());
    }
    void theIndexIsPrivate() {
        struct stat st;
        QTRY_VERIFY(::stat(QFile::encodeName(tmp_.path() + QStringLiteral("/index.sfidx")).constData(), &st) == 0);
        QCOMPARE(int(st.st_mode & 0777), 0600);
    }
    void picture() {
        const QString to = qEnvironmentVariable("SEEKLING_PICTURE");
        if (to.isEmpty()) QSKIP("SEEKLING_PICTURE is not set");
        type(QString());
        names();
        QVERIFY(w_->grab().save(to));
    }
};

QTEST_MAIN(WindowTests)
#include "window_tests.moc"
