#pragma once
#include "model.h"
#include "news.h"
#include "server.h"
#include <QMainWindow>
#include <QSettings>
#include <QTimer>

class QActionGroup;
class QButtonGroup;
class QFrame;
class QLabel;
class QLineEdit;
class QMenu;
class QProgressBar;
class QPushButton;
class QSystemTrayIcon;
class QTreeView;

class Window : public QMainWindow {
    Q_OBJECT
public:
    // `data` is where the settings and the index are kept.
    Window(const QString &program, const QString &data, QWidget *parent = nullptr);
    // Chooses folders on the first start, and then starts the index. `ask` is false in tests.
    void begin(bool ask);
    // Brings the window to the front, for a second start of the program.
    void present(const QByteArray &token);
    bool hasTray() const;

    // Folders indexed until others are chosen.
    QList<QByteArray> roots() const;
    void setRoots(const QList<QByteArray> &roots);
    QTreeView *list() const { return list_; }
    QLineEdit *box() const { return box_; }
    Model *model() const { return model_; }
    QString said() const;
    // The paths selected. Fetches those that were never on screen; nothing if there are too many or they can't be had.
    QList<QByteArray> selected();

signals:
    void searched();

protected:
    void closeEvent(QCloseEvent *e) override;
    bool eventFilter(QObject *o, QEvent *e) override;

private:
    void buildMenu();
    void buildList();
    void search();
    void refresh();
    void take(quint64 id, quint64 count, quint64 micros, bool more);
    bool answered();
    void runPending();
    void restoreSelection(int first, int last);
    void status();
    void act(const std::function<void(const QList<QByteArray> &)> &what);
    void open();
    void reveal();
    void copy(bool cut);
    void copyPaths();
    void trash();
    void click(int column);
    void rename();
    void menuAt(const QPoint &at);
    void chooseFolders();
    void help();
    // The search is remembered as a recent one, because something was done with a result.
    void used();
    void fillSearches();
    void keepFilter(const QString &name, const QString &query);
    void insert(const QString &text);
    QStringList own() const;
    void setUpdates(bool on);
    void lookForNews();
    void banner(const QString &version);
    void setTray(bool on);
    Q_INVOKABLE void complain(const QString &why);

    QSettings settings_;
    Server server_;
    Model *model_;
    News news_;
    QLineEdit *box_;
    QButtonGroup *filters_;
    QTreeView *list_;
    QLabel *status_, *note_, *news_text_;
    QProgressBar *busy_;
    QPushButton *choose_;
    QFrame *news_bar_;
    QMenu *menu_, *row_menu_, *searches_;
    QAction *counting_, *hidden_, *updates_, *tray_action_;
    QSystemTrayIcon *tray_ = nullptr;
    QTimer typing_, again_, hourly_;
    quint64 id_ = 0, count_ = 0, micros_ = 0, files_ = 0, denied_ = 0, unwatched_ = 0;
    bool more_ = false, scanning_ = false, fresh_ = true, leaving_ = false, late_ = false;
    // The rows on screen are not yet of the search asked for now.
    bool stale_ = false;
    // An Enter that waits for those rows.
    enum class Pending { None, Open, Reveal };
    Pending pending_ = Pending::None;
    QString wrong_;
    // The filter that the text in the box makes or ends.
    QString made_, made_query_;
    QStringList recent_;
    // What was selected before the same search was made again.
    QSet<QByteArray> kept_;
    QByteArray kept_current_;
    int kept_scroll_ = 0;
    // The column that the list is sorted by.
    int sorted_ = 0;
};
