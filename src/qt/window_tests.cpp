// Drives the real window and the real `sf`, whose path is in SEEKLING_SF, on files in a temporary folder.
#include "files.h"
#include "window.h"
#include <QApplication>
#include <QClipboard>
#include <QHeaderView>
#include <QLineEdit>
#include <QMenu>
#include <QTemporaryDir>
#include <QTreeView>
#include <QtTest>
#include <sys/stat.h>

static void put(const QByteArray &path, const QByteArray &what = "x") {
    FILE *f = std::fopen(path.constData(), "wb");
    QVERIFY(f);
    std::fwrite(what.constData(), 1, size_t(what.size()), f);
    std::fclose(f);
}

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
        for (QAction *x : w_->actions()) if (x->isCheckable()) a = x;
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
        QVERIFY(w_->model()->index(0, 0).data(Qt::ToolTipRole).toString().contains(QStringLiteral("&lt;b&gt;")));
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
