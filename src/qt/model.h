// The results. Only the rows on screen are fetched, so a million of them cost nothing.
#pragma once
#include "server.h"
#include <QAbstractTableModel>
#include <QHash>
#include <QIcon>
#include <QMimeDatabase>
#include <QQueue>
#include <QSet>

class Model : public QAbstractTableModel {
    Q_OBJECT
public:
    enum Column { Name, Folder, Size, Time, Opened, Columns };
    static constexpr int Page = 256;
    explicit Model(Server *server, QObject *parent = nullptr);

    int rowCount(const QModelIndex &up = {}) const override;
    int columnCount(const QModelIndex &up = {}) const override;
    QVariant data(const QModelIndex &at, int role) const override;
    QVariant headerData(int n, Qt::Orientation o, int role) const override;
    Qt::ItemFlags flags(const QModelIndex &at) const override;
    QMimeData *mimeData(const QModelIndexList &list) const override;
    Qt::DropActions supportedDragActions() const override { return Qt::CopyAction | Qt::MoveAction | Qt::LinkAction; }

    // Shows the results of search `id`.
    void show(quint64 id, quint64 count);
    const Row *row(int n) const;
    // Asks for the page that row `n` is on, if nobody has yet.
    void want(int n) const;

signals:
    void loaded(int first, int last);
    // The index changed since the search, so its other rows can't be had any more.
    void stale();

private:
    Server *server_;
    quint64 id_ = 0;
    int count_ = 0;
    QHash<int, Row> rows_;
    mutable QSet<int> asked_;
    mutable QQueue<int> pending_;
    QMimeDatabase kinds_;
    mutable QHash<QString, QIcon> icons_;
};
