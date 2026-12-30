// Looks for a newer version, only once the user said yes and at most once a day. It reads one public page of GitHub, sends
// nothing about the user, and neither downloads nor installs anything.
#pragma once
#include <QNetworkAccessManager>
#include <QObject>
#include <QUrl>

extern const char *const RELEASES;

// The newest version that GitHub's answer names, if it is newer than `current`. Only three numbers are taken from it.
QString newerRelease(const QByteArray &answer, const QString &current);
bool due(bool on, qint64 checked, qint64 today);
// Whether a request that ended like this never got to the server.
bool unasked(int error);

class News : public QObject {
    Q_OBJECT
public:
    using QObject::QObject;
    // Where to ask. The tests have a page of their own.
    QUrl page{QStringLiteral("https://api.github.com/repos/PavluntiyJ/seekling/releases/latest")};
    void look();
signals:
    // An answer came. `version` is empty if there is nothing newer.
    void answered(const QString &version);
    // The address of the server could not be found, as without a network, so it was not asked.
    void unreached();

private:
    QNetworkAccessManager net_;
    bool busy_ = false;
};
