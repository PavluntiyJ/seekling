#include "news.h"
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkReply>
#include <QRegularExpression>
#include <QVersionNumber>

const char *const RELEASES = "https://github.com/PavluntiyJ/seekling/releases/latest";
static constexpr qint64 MAX_ANSWER = 4 * 1024 * 1024;

QString newerRelease(const QByteArray &answer, const QString &current) {
    static const QRegularExpression form(QStringLiteral("\\Av?([0-9]{1,5}\\.[0-9]{1,5}\\.[0-9]{1,5})\\z"));
    const auto m = form.match(QJsonDocument::fromJson(answer).object().value(QLatin1String("tag_name")).toString());
    if (!m.hasMatch()) return {};
    const auto there = QVersionNumber::fromString(m.captured(1));
    return there > QVersionNumber::fromString(current) ? there.toString() : QString();
}

bool due(bool on, qint64 checked, qint64 today) { return on && checked != today; }

bool unasked(int error) {
    return error == QNetworkReply::HostNotFoundError || error == QNetworkReply::TemporaryNetworkFailureError || error == QNetworkReply::NetworkSessionFailedError;
}

void News::look() {
    if (busy_) return;
    busy_ = true;
    QNetworkRequest r(page);
    r.setHeader(QNetworkRequest::UserAgentHeader, QStringLiteral("Seekling"));
    // Otherwise Qt would tell GitHub the user's language.
    r.setRawHeader("Accept-Language", "en");
    r.setTransferTimeout(15000);
    r.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::SameOriginRedirectPolicy);
    r.setAttribute(QNetworkRequest::CookieLoadControlAttribute, QNetworkRequest::Manual);
    r.setAttribute(QNetworkRequest::CookieSaveControlAttribute, QNetworkRequest::Manual);
    QNetworkReply *a = net_.get(r);
    connect(a, &QNetworkReply::downloadProgress, a, [a](qint64 got, qint64) { if (got > MAX_ANSWER) a->abort(); });
    connect(a, &QNetworkReply::finished, this, [this, a] {
        busy_ = false;
        a->deleteLater();
        // Whatever else went wrong, that was it for today.
        if (a->error() == QNetworkReply::NoError) emit answered(newerRelease(a->readAll(), QStringLiteral(SEEKLING_VERSION)));
        else if (unasked(a->error())) emit unreached();
    });
}
