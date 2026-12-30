// Looks for a newer version, only once the user said yes and at most once a day. It reads one public page of GitHub, sends
// nothing about the user, and neither downloads nor installs anything.
#pragma once
#include <QNetworkAccessManager>
#include <QObject>

extern const char *const RELEASES;

// The newest version that GitHub's answer names, if it is newer than `current`. Only three numbers are taken from it.
QString newerRelease(const QByteArray &answer, const QString &current);
bool due(bool on, qint64 checked, qint64 today);

class News : public QObject {
    Q_OBJECT
public:
    using QObject::QObject;
    void look();
signals:
    // An answer came. `version` is empty if there is nothing newer.
    void answered(const QString &version);

private:
    QNetworkAccessManager net_;
    bool busy_ = false;
};
