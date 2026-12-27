#include <atomic>
#include <memory>

#include <v8-array-buffer.h>

namespace {

class BoundedAllocator final : public v8::ArrayBuffer::Allocator {
 public:
  BoundedAllocator(size_t limit, bool (*reserve_shared)(size_t),
                   void (*release_shared)(size_t))
      : native_(NewDefaultAllocator()),
        limit_(limit),
        reserve_shared_(reserve_shared),
        release_shared_(release_shared) {}

  void* Allocate(size_t length) override { return AllocateBytes(length, true); }

  void* AllocateUninitialized(size_t length) override {
    return AllocateBytes(length, false);
  }

  void Free(void* data, size_t length) override {
    native_->Free(data, length);
    ReleaseBytes(length);
  }

  size_t MaxAllocationSize() const override { return limit_; }

  v8::PageAllocator* GetPageAllocator() override {
    return native_->GetPageAllocator();
  }

#ifdef V8_ENABLE_SANDBOX
  bool TryReservePageBackingStoreBytes(size_t length) override {
    return ReserveBytes(length);
  }

  void ReleasePageBackingStoreBytes(size_t length) override {
    ReleaseBytes(length);
  }
#endif

 private:
  bool ReserveBytes(size_t length) {
    auto used = used_.load(std::memory_order_relaxed);
    do {
      if (length > limit_ - used) return false;
    } while (!used_.compare_exchange_weak(used, used + length,
                                         std::memory_order_relaxed));
    if (reserve_shared_(length)) return true;
    used_.fetch_sub(length, std::memory_order_relaxed);
    return false;
  }

  void ReleaseBytes(size_t length) {
    release_shared_(length);
    used_.fetch_sub(length, std::memory_order_relaxed);
  }

  void* AllocateBytes(size_t length, bool zero) {
    if (!ReserveBytes(length)) return nullptr;
    // Preserve the native address-space placement and initialization rules.
    void* data = zero ? native_->Allocate(length)
                      : native_->AllocateUninitialized(length);
    if (data == nullptr) ReleaseBytes(length);
    return data;
  }

  const std::unique_ptr<Allocator> native_;
  const size_t limit_;
  bool (*const reserve_shared_)(size_t);
  void (*const release_shared_)(size_t);
  std::atomic<size_t> used_{0};
};

}  // namespace

extern "C" v8::ArrayBuffer::Allocator* rook_new_array_buffer_allocator(
    size_t limit, bool (*reserve_shared)(size_t), void (*release_shared)(size_t)) {
#ifdef V8_ENABLE_SANDBOX
  v8::ArrayBuffer::Allocator::RequireRookPageBudgetV1();
#endif
  return new BoundedAllocator(limit, reserve_shared, release_shared);
}
