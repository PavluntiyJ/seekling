// Talks to `sf serve`, which has the index. The lines are described in crates/seekling-linux/src/serve.rs.
#pragma once
#include <QByteArray>
#include <QList>
#include <QObject>
#include <QProcess>
#include <QStringList>

QByteArray escaped(const QByteArray &field);
QList<QByteArray> fieldsOf(const QByteArray &line);

struct Row {
    QByteArray path;
    quint64 size = 0;
    quint32 time = 0;
    quint8 flags = 0;
    // How often it was opened from here.
    quint32 opened = 0;
    bool dir() const { return flags & 1; }
};

class Server : public QObject {
    Q_OBJECT
public:
    Server(QString program, QString cache, QObject *parent = nullptr);
    ~Server() override;
    void start();
    void setRoots(const QList<QByteArray> &roots);
    void scan();
    // The user's own filters: a name and its search, in turn.
    void setOwn(const QStringList &own);
    void opened(const QList<QByteArray> &paths);
    void moved(const QByteArray &from, const QByteArray &to);
    void forget();
    void find(quint64 id, const QByteArray &sort, bool desc, const QString &filter, const QString &text);
    void rows(quint64 id, quint64 from, quint64 count);

signals:
    void state(bool scanning, quint64 files, quint64 denied, quint64 unwatched);
    void changed();
    void found(quint64 id, quint64 count, quint64 micros, bool more);
    void bad(quint64 id, const QString &why);
    // The search was the making of a filter, or its end if `query` is empty.
    void filter(quint64 id, const QString &name, const QString &query);
    void row(quint64 id, quint64 place, const Row &row);
    void end(quint64 id);
    void failed(const QString &why);
    void restarted();

private:
    void send(const QList<QByteArray> &fields);
    void take();
    void obey(const QByteArray &line);
    QString program_, cache_;
    QProcess process_;
    QByteArray buffer_;
    QList<QByteArray> roots_;
    QStringList own_;
    int crashes_ = 0;
    bool closing_ = false;
};
