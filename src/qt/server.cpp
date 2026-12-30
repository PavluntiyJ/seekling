#include "server.h"

QByteArray escaped(const QByteArray &field) {
    QByteArray out;
    out.reserve(field.size());
    for (char c : field) {
        if (c == '\t') out += "\\t";
        else if (c == '\n') out += "\\n";
        else if (c == '\\') out += "\\\\";
        else out += c;
    }
    return out;
}

QList<QByteArray> fieldsOf(const QByteArray &line) {
    QList<QByteArray> out;
    QByteArray f;
    for (qsizetype i = 0; i < line.size(); ++i) {
        char c = line[i];
        if (c == '\t') {
            out << f;
            f.clear();
        } else if (c == '\\' && i + 1 < line.size()) {
            char e = line[++i];
            f += e == 't' ? '\t' : e == 'n' ? '\n' : e;
        } else {
            f += c;
        }
    }
    return out << f;
}

Server::Server(QString program, QString cache, QObject *parent) : QObject(parent), program_(std::move(program)), cache_(std::move(cache)) {
    process_.setProcessChannelMode(QProcess::ForwardedErrorChannel);
    connect(&process_, &QProcess::readyReadStandardOutput, this, &Server::take);
    connect(&process_, &QProcess::errorOccurred, this, [this](QProcess::ProcessError e) {
        if (e == QProcess::FailedToStart) emit failed(tr("The search program could not be started: %1").arg(program_));
    });
    connect(&process_, &QProcess::finished, this, [this] {
        if (closing_) return;
        // Once may be bad luck. More than that would go on for ever.
        if (++crashes_ > 3) {
            emit failed(tr("The search program ended unexpectedly. Start Seekling again."));
            return;
        }
        start();
        setOwn(own_);
        setRoots(roots_);
        emit restarted();
    });
}

Server::~Server() {
    closing_ = true;
    if (process_.state() == QProcess::NotRunning) return;
    process_.closeWriteChannel();
    if (!process_.waitForFinished(3000)) {
        process_.kill();
        process_.waitForFinished(1000);
    }
}

void Server::start() {
    buffer_.clear();
    process_.start(program_, {QStringLiteral("serve"), cache_});
}

void Server::send(const QList<QByteArray> &fields) {
    if (process_.state() == QProcess::NotRunning) return;
    QByteArray line;
    for (const QByteArray &f : fields) {
        if (!line.isEmpty()) line += '\t';
        line += escaped(f);
    }
    process_.write(line + '\n');
}

void Server::setRoots(const QList<QByteArray> &roots) {
    roots_ = roots;
    send(QList<QByteArray>{"roots"} + roots);
}
void Server::setOwn(const QStringList &own) {
    own_ = own;
    QList<QByteArray> f{"own"};
    for (const QString &s : own) f << s.toUtf8();
    send(f);
}
void Server::opened(const QList<QByteArray> &paths) {
    // `sf serve` ends at a line of more than 16 MiB, so many paths take several.
    QList<QByteArray> f{"opened"};
    qsizetype size = f[0].size();
    for (const QByteArray &p : paths) {
        const qsizetype more = 1 + escaped(p).size();
        if (f.size() > 1 && size + more >= 512 * 1024) {
            send(f);
            f.resize(1);
            size = f[0].size();
        }
        f << p;
        size += more;
    }
    if (f.size() > 1) send(f);
}
void Server::moved(const QByteArray &from, const QByteArray &to) { send({"moved", from, to}); }
void Server::forget() { send({"forget"}); }
void Server::scan() { send({"scan"}); }
void Server::find(quint64 id, const QByteArray &sort, bool desc, const QString &filter, const QString &text) {
    send({"find", QByteArray::number(id), sort, desc ? "1" : "0", filter.toUtf8(), text.toUtf8()});
}
void Server::rows(quint64 id, quint64 from, quint64 count) {
    send({"rows", QByteArray::number(id), QByteArray::number(from), QByteArray::number(count)});
}

void Server::take() {
    buffer_ += process_.readAllStandardOutput();
    qsizetype from = 0;
    for (qsizetype to; (to = buffer_.indexOf('\n', from)) >= 0; from = to + 1) obey(buffer_.mid(from, to - from));
    buffer_.remove(0, from);
}

void Server::obey(const QByteArray &line) {
    const QList<QByteArray> f = fieldsOf(line);
    const QByteArray &verb = f[0];
    if (verb == "state" && f.size() == 5) emit state(f[1] == "scanning", f[2].toULongLong(), f[3].toULongLong(), f[4].toULongLong());
    else if (verb == "changed") emit changed();
    else if (verb == "found" && f.size() == 5) emit found(f[1].toULongLong(), f[2].toULongLong(), f[3].toULongLong(), f[4] == "1");
    else if (verb == "bad" && f.size() == 3) emit bad(f[1].toULongLong(), QString::fromUtf8(f[2]));
    else if (verb == "end" && f.size() == 2) emit end(f[1].toULongLong());
    else if (verb == "filter" && f.size() == 4) emit filter(f[1].toULongLong(), QString::fromUtf8(f[2]), QString::fromUtf8(f[3]));
    else if (verb == "row" && f.size() == 8)
        emit row(f[1].toULongLong(), f[2].toULongLong(), Row{f[7], f[3].toULongLong(), f[4].toUInt(), quint8(f[5].toUInt()), f[6].toUInt()});
}
