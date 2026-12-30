#include "files.h"
#include <QCoreApplication>
#include <QFile>
#include <QUrl>
#include <cerrno>
#include <cstring>
#include <fcntl.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

QString usable(const QByteArray &path) {
    if (!path.startsWith('/')) return {};
    const QString s = QFile::decodeName(path);
    return QFile::encodeName(s) == path ? s : QString();
}

QString shown(const QByteArray &bytes) {
    QString s = QString::fromUtf8(bytes);
    for (QChar &c : s) {
        const ushort u = c.unicode();
        if (u < 32 || (u >= 0x7F && u < 0xA0) || u == 0x2028 || u == 0x2029 || (u >= 0x202A && u <= 0x202E) || (u >= 0x2066 && u <= 0x2069)) c = QChar(0xFFFD);
    }
    return s;
}

QByteArray nameOf(const QByteArray &path) { return path == "/" ? path : path.mid(path.lastIndexOf('/') + 1); }
QByteArray folderOf(const QByteArray &path) {
    const qsizetype at = path.lastIndexOf('/');
    return at <= 0 ? QByteArray("/") : path.left(at);
}

bool there(const QByteArray &path) {
    struct stat st;
    return ::lstat(path.constData(), &st) == 0;
}

static QString text(const char *s) { return QCoreApplication::translate("files", s); }

QString badName(const QString &name) {
    if (name.isEmpty()) return text("A name can't be empty.");
    if (name == QLatin1String(".") || name == QLatin1String("..")) return text("That name stands for a folder.");
    if (name.contains(u'/') || name.contains(QChar(0))) return text("A name can't contain a slash.");
    // Where names are not in UTF-8, some letters would turn into question marks.
    if (QFile::decodeName(QFile::encodeName(name)) != name) return text("This system can't write that name.");
    if (QFile::encodeName(name).size() > 255) return text("That name is too long.");
    return {};
}

QString renameTo(const QByteArray &path, const QString &name) {
    if (const QString why = badName(name); !why.isEmpty()) return why;
    const QByteArray up = folderOf(path);
    const QByteArray to = (up == "/" ? up : up + '/') + QFile::encodeName(name);
    // The kernel checks and renames in one step, so nothing can appear in between.
    if (::syscall(SYS_renameat2, AT_FDCWD, path.constData(), AT_FDCWD, to.constData(), 1u /* RENAME_NOREPLACE */) == 0) return {};
    if (errno == EEXIST) return text("There is already something with that name.");
    if (errno == EINVAL || errno == ENOSYS) return text("This file system can't rename safely.");
    return QString::fromLocal8Bit(std::strerror(errno));
}

QMimeData *mimeOf(const QList<QByteArray> &paths, bool cut) {
    QList<QUrl> urls;
    QStringList lines;
    for (const QByteArray &p : paths) {
        const QString s = usable(p);
        if (s.isEmpty()) continue;
        urls << QUrl::fromLocalFile(s);
        lines << s;
    }
    auto *m = new QMimeData;
    m->setUrls(urls);
    m->setText(lines.join(u'\n'));
    // How KDE and GNOME tell cutting from copying.
    m->setData(QStringLiteral("application/x-kde-cutselection"), cut ? "1" : "0");
    QByteArray gnome = cut ? "cut" : "copy";
    for (const QUrl &u : urls) gnome += '\n' + u.toEncoded();
    m->setData(QStringLiteral("x-special/gnome-copied-files"), gnome);
    return m;
}
