// Talks to `sf serve`, which has the index. The lines are described in src/linux/serve.blood.
#pragma once
#include <QByteArray>
#include <QList>
#include <QObject>
#include <QProcess>

QByteArray escaped(const QByteArray &field);
QList<QByteArray> fieldsOf(const QByteArray &line);

struct Row {
    QByteArray path;
    quint64 size = 0;
    quint32 time = 0;
    quint8 flags = 0;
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
    void find(quint64 id, const QByteArray &sort, bool desc, const QString &filter, const QString &text);
    void rows(quint64 id, quint64 from, quint64 count);

signals:
    void state(bool scanning, quint64 files, quint64 denied, quint64 unwatched);
    void changed();
    void found(quint64 id, quint64 count, quint64 micros, bool more);
    void bad(quint64 id, const QString &why);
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
    int crashes_ = 0;
    bool closing_ = false;
};
