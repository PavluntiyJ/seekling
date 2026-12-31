#include "model.h"
#include "files.h"
#include <QDateTime>
#include <QLocale>
#include <limits>

Model::Model(Server *server, QObject *parent) : QAbstractTableModel(parent), server_(server) {
    connect(server, &Server::row, this, [this](quint64 id, quint64 place, const Row &r) {
        if (id == id_ && place < quint64(count_)) rows_.insert(int(place), r);
    });
    connect(server, &Server::end, this, [this](quint64 id) {
        if (id != id_ || pending_.isEmpty()) return;
        const int from = pending_.dequeue() * Page;
        if (from >= count_) return;
        if (!rows_.contains(from)) {
            emit stale();
            return;
        }
        const int to = qMin(from + Page, count_) - 1;
        emit dataChanged(index(from, 0), index(to, Columns - 1));
        emit loaded(from, to);
    });
}

int Model::rowCount(const QModelIndex &up) const { return up.isValid() ? 0 : count_; }
int Model::columnCount(const QModelIndex &up) const { return up.isValid() ? 0 : Columns; }

void Model::show(quint64 id, quint64 count) {
    beginResetModel();
    id_ = id;
    count_ = int(qMin<quint64>(count, std::numeric_limits<int>::max() - Page));
    rows_.clear();
    asked_.clear();
    pending_.clear();
    endResetModel();
}

const Row *Model::row(int n) const {
    const auto it = rows_.constFind(n);
    return it == rows_.constEnd() ? nullptr : &*it;
}

void Model::want(int n) const {
    const int page = n / Page;
    if (n < 0 || n >= count_ || asked_.contains(page)) return;
    asked_.insert(page);
    pending_.enqueue(page);
    server_->rows(id_, quint64(page) * Page, Page);
}

QVariant Model::data(const QModelIndex &at, int role) const {
    if (!at.isValid()) return {};
    if (role == Qt::TextAlignmentRole && (at.column() == Size || at.column() == Opened)) return int(Qt::AlignRight | Qt::AlignVCenter);
    if (role != Qt::DisplayRole && role != Qt::DecorationRole && role != Qt::ToolTipRole && role != Qt::EditRole) return {};
    const Row *r = row(at.row());
    if (!r) {
        want(at.row());
        return role == Qt::DisplayRole && at.column() == Name ? QVariant(QStringLiteral("…")) : QVariant();
    }
    // In tags of its own, or a name without any would show its escapes.
    if (role == Qt::ToolTipRole) return QString(QStringLiteral("<p style='white-space:pre'>") + shown(r->path).toHtmlEscaped() + QStringLiteral("</p>"));
    if (role == Qt::DecorationRole) {
        if (at.column() != Name) return {};
        // By the name only: the file itself is not touched.
        const QString file = shown(nameOf(r->path));
        const QString key = r->dir() ? QStringLiteral("/") : file.section(u'.', -1).toLower();
        auto it = icons_.find(key);
        if (it == icons_.end()) {
            if (icons_.size() > 4096) icons_.clear();
            const QMimeType t = kinds_.mimeTypeForFile(file, QMimeDatabase::MatchExtension);
            it = icons_.insert(key, r->dir() ? QIcon::fromTheme(QStringLiteral("folder")) : QIcon::fromTheme(t.iconName(), QIcon::fromTheme(t.genericIconName(), QIcon::fromTheme(QStringLiteral("text-x-generic")))));
        }
        return *it;
    }
    switch (at.column()) {
    case Name: return shown(nameOf(r->path));
    case Folder: return shown(folderOf(r->path));
    case Size: return r->dir() ? QVariant() : QLocale().formattedDataSize(qint64(r->size));
    case Time: return r->time == 0 ? QVariant() : QLocale().toString(QDateTime::fromSecsSinceEpoch(r->time), QLocale::ShortFormat);
    case Opened: return r->opened == 0 ? QVariant() : QLocale().toString(r->opened);
    }
    return {};
}

QVariant Model::headerData(int n, Qt::Orientation o, int role) const {
    if (o != Qt::Horizontal || role != Qt::DisplayRole) return {};
    switch (n) {
    case Name: return tr("Name");
    case Folder: return tr("Folder");
    case Size: return tr("Size");
    case Time: return tr("Modified");
    case Opened: return tr("Opened");
    }
    return {};
}

Qt::ItemFlags Model::flags(const QModelIndex &at) const {
    if (!at.isValid()) return {};
    return Qt::ItemIsEnabled | Qt::ItemIsSelectable | Qt::ItemNeverHasChildren | (row(at.row()) ? Qt::ItemIsDragEnabled : Qt::NoItemFlags);
}

QMimeData *Model::mimeData(const QModelIndexList &list) const {
    QList<QByteArray> paths;
    for (const QModelIndex &i : list) {
        if (i.column() != Name) continue;
        const Row *r = row(i.row());
        // Part of a selection is worse than nothing.
        if (!r) return nullptr;
        paths << r->path;
    }
    return mimeOf(paths, false);
}
