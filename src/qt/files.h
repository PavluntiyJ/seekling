// What is done with files. Names are bytes on Linux; one that Qt can't turn into text and back is left alone.
#pragma once
#include <QByteArray>
#include <QMimeData>
#include <QString>

// The path as Qt wants it, or nothing if that would name another file.
QString usable(const QByteArray &path);
// For showing only: control characters and those that turn text around are made visible.
QString shown(const QByteArray &bytes);
QByteArray nameOf(const QByteArray &path);
QByteArray folderOf(const QByteArray &path);
// Whether there is something with this name, a broken link too.
bool there(const QByteArray &path);
// What is wrong with a new name, or nothing.
QString badName(const QString &name);
// Renames without ever replacing another file. Returns what went wrong, or nothing.
QString renameTo(const QByteArray &path, const QString &name);
QMimeData *mimeOf(const QList<QByteArray> &paths, bool cut);
