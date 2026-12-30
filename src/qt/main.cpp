#include "window.h"
#include <QApplication>
#include <QCommandLineParser>
#include <QDBusConnection>
#include <QDBusMessage>
#include <QDir>
#include <QFileInfo>
#include <QMessageBox>
#include <QStandardPaths>

static const QString ID = QStringLiteral("io.github.pavluntiyj.seekling");

// What a second start of the program calls.
class Door : public QObject {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "io.github.pavluntiyj.seekling")
public:
    explicit Door(Window *w) : QObject(w), w_(w) {}
public slots:
    Q_SCRIPTABLE void Show(const QByteArray &token) { w_->present(token); }
private:
    Window *w_;
};

int main(int argc, char **argv) {
    QApplication app(argc, argv);
    QApplication::setApplicationName(QStringLiteral("seekling"));
    QApplication::setApplicationDisplayName(QStringLiteral("Seekling"));
    QApplication::setApplicationVersion(QStringLiteral(SEEKLING_VERSION));
    QApplication::setDesktopFileName(ID);
    QApplication::setWindowIcon(QIcon::fromTheme(ID, QIcon(QStringLiteral(":/icon.png"))));
    QApplication::setQuitOnLastWindowClosed(false);

    QCommandLineParser args;
    args.setApplicationDescription(QStringLiteral("Search files as you type."));
    args.addHelpOption();
    args.addVersionOption();
    const QCommandLineOption where(QStringLiteral("data"), QStringLiteral("Keep the settings and the index in this folder, apart from other copies."), QStringLiteral("folder"));
    const QCommandLineOption hidden(QStringLiteral("hidden"), QStringLiteral("Start in the notification area, if Seekling is set to keep running there."));
    args.addOptions({where, hidden});
    args.process(app);

    if (!__builtin_cpu_supports("avx2")) {
        QMessageBox::critical(nullptr, QStringLiteral("Seekling"), QStringLiteral("Seekling needs a processor with AVX2."));
        return 1;
    }
    const bool own = args.isSet(where);
    // One window per user. A copy with a data folder of its own stands alone.
    auto bus = QDBusConnection::sessionBus();
    if (!own && bus.isConnected() && !bus.registerService(ID)) {
        auto m = QDBusMessage::createMethodCall(ID, QStringLiteral("/"), ID, QStringLiteral("Show"));
        m << qgetenv("XDG_ACTIVATION_TOKEN");
        return bus.call(m, QDBus::Block, 5000).type() == QDBusMessage::ReplyMessage ? 0 : 1;
    }
    const QString data = own ? QDir(args.value(where)).absolutePath() : QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + QStringLiteral("/seekling");
    // Only for the user from the start. A folder that was there already and was asked for by name keeps its rights.
    const auto only = QFile::ReadOwner | QFile::WriteOwner | QFile::ExeOwner;
    const bool made = QDir(data).exists() || (QDir().mkpath(QFileInfo(data).path()) && (QDir().mkdir(data, only) || QDir(data).exists()));
    if (!made || (!own && !QFile::setPermissions(data, only))) {
        QMessageBox::critical(nullptr, QStringLiteral("Seekling"), QStringLiteral("Seekling can't use its data folder:\n%1").arg(data));
        return 1;
    }
    Window w(QApplication::applicationDirPath() + QStringLiteral("/sf"), data);
    Door door(&w);
    if (!own) bus.registerObject(QStringLiteral("/"), &door, QDBusConnection::ExportScriptableSlots);
    if (!args.isSet(hidden) || !w.hasTray()) w.show();
    w.begin(!own);
    return QApplication::exec();
}
#include "main.moc"
