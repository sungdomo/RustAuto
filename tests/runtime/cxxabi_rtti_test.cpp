#include <cstddef>
#include <cstdint>
#include <typeinfo>

extern "C" bool __rustauto_catch_match(const std::type_info *thrown_ti,
                                       const std::type_info *catch_ti,
                                       void *thrown_obj,
                                       void **out_adjusted) noexcept;

namespace {

template <typename T>
__attribute__((noinline)) T *opaque_ptr(T *p) noexcept {
  __asm__ volatile("" : "+r"(p));
  return p;
}

/* 1. Single inheritance hierarchy */
struct SBase {
  int a = 1;
  virtual ~SBase() = default;
};

struct SMid : SBase {
  int b = 2;
};

struct SLeaf : SMid {
  int c = 3;
};

struct SOther : SBase {
  int d = 4;
};

/* 2. Multiple inheritance hierarchy */
struct MBase1 {
  int m1 = 10;
  virtual ~MBase1() = default;
};

struct MBase2 {
  int m2 = 20;
  virtual ~MBase2() = default;
};

struct MDerived : MBase1, MBase2 {
  int m3 = 30;
};

/* 3. Virtual diamond hierarchy */
struct VRoot {
  int vr = 100;
  virtual ~VRoot() = default;
};

struct VLeft : virtual VRoot {
  int vl = 101;
};

struct VRight : virtual VRoot {
  int vri = 102;
};

struct VDiamond : VLeft, VRight {
  int vd = 103;
};

/* 4. Ambiguous non-virtual diamond hierarchy */
struct ARoot {
  int ar = 200;
  virtual ~ARoot() = default;
};

struct ALeft : ARoot {
  int al = 201;
};

struct ARight : ARoot {
  int ari = 202;
};

struct AHandle {
  int ah = 203;
  virtual ~AHandle() = default;
};

struct ADiamond : ALeft, ARight, AHandle {
  int ad = 204;
};

/* 5. Private inheritance hierarchy */
struct PrivWrap : private SBase, public AHandle {
  int pw = 300;
  SBase *as_private_base() noexcept { return static_cast<SBase *>(this); }
};

int test_single_inheritance() {
  SLeaf leaf;
  SMid mid;
  SBase *b_leaf = opaque_ptr(static_cast<SBase *>(&leaf));
  SBase *b_mid = opaque_ptr(static_cast<SBase *>(&mid));

  if (dynamic_cast<SLeaf *>(b_leaf) != &leaf)
    return 10;
  if (dynamic_cast<SMid *>(b_leaf) != static_cast<SMid *>(&leaf))
    return 11;
  if (dynamic_cast<SOther *>(b_leaf) != nullptr)
    return 12;
  if (dynamic_cast<SLeaf *>(b_mid) != nullptr)
    return 13;

  void *adj = nullptr;
  if (!__rustauto_catch_match(&typeid(SLeaf), &typeid(SBase), &leaf, &adj) ||
      adj != static_cast<SBase *>(&leaf))
    return 14;
  if (!__rustauto_catch_match(&typeid(SLeaf), &typeid(SMid), &leaf, &adj) ||
      adj != static_cast<SMid *>(&leaf))
    return 15;
  if (!__rustauto_catch_match(&typeid(SLeaf), &typeid(SLeaf), &leaf, &adj) ||
      adj != &leaf)
    return 16;
  if (__rustauto_catch_match(&typeid(SLeaf), &typeid(SOther), &leaf, &adj))
    return 17;

  SLeaf *p_leaf = &leaf;
  if (!__rustauto_catch_match(&typeid(SLeaf *), &typeid(SBase *), &p_leaf, &adj) ||
      adj != static_cast<SBase *>(&leaf))
    return 18;
  if (!__rustauto_catch_match(&typeid(SLeaf *), &typeid(const SBase *), &p_leaf, &adj) ||
      adj != static_cast<const SBase *>(&leaf))
    return 19;
  if (!__rustauto_catch_match(&typeid(SLeaf *), &typeid(void *), &p_leaf, &adj) ||
      adj != &leaf)
    return 20;
  if (__rustauto_catch_match(&typeid(SLeaf *), &typeid(SOther *), &p_leaf, &adj))
    return 21;

  return 0;
}

int test_multiple_inheritance() {
  MDerived md;
  MBase1 *b1 = opaque_ptr(static_cast<MBase1 *>(&md));
  MBase2 *b2 = opaque_ptr(static_cast<MBase2 *>(&md));

  if (static_cast<void *>(b2) == static_cast<void *>(&md))
    return 30;
  if (dynamic_cast<MDerived *>(b1) != &md)
    return 31;
  if (dynamic_cast<MDerived *>(b2) != &md)
    return 32;
  if (dynamic_cast<MBase2 *>(b1) != static_cast<MBase2 *>(&md))
    return 33;
  if (dynamic_cast<MBase1 *>(b2) != static_cast<MBase1 *>(&md))
    return 34;

  void *adj = nullptr;
  if (!__rustauto_catch_match(&typeid(MDerived), &typeid(MBase2), &md, &adj) ||
      adj != static_cast<MBase2 *>(&md))
    return 35;

  MDerived *p_md = &md;
  if (!__rustauto_catch_match(&typeid(MDerived *), &typeid(MBase2 *), &p_md, &adj) ||
      adj != static_cast<MBase2 *>(&md))
    return 36;

  return 0;
}

int test_virtual_bases() {
  VDiamond vd;
  VRoot *vr = opaque_ptr(static_cast<VRoot *>(&vd));
  VLeft *vl = opaque_ptr(static_cast<VLeft *>(&vd));
  VRight *vri = opaque_ptr(static_cast<VRight *>(&vd));

  if (dynamic_cast<VDiamond *>(vr) != &vd)
    return 40;
  if (dynamic_cast<VLeft *>(vr) != static_cast<VLeft *>(&vd))
    return 41;
  if (dynamic_cast<VRight *>(vr) != static_cast<VRight *>(&vd))
    return 42;
  if (dynamic_cast<VRight *>(vl) != static_cast<VRight *>(&vd))
    return 43;
  if (dynamic_cast<VLeft *>(vri) != static_cast<VLeft *>(&vd))
    return 44;
  if (dynamic_cast<VRoot *>(vri) != static_cast<VRoot *>(&vd))
    return 45;

  void *adj = nullptr;
  if (!__rustauto_catch_match(&typeid(VDiamond), &typeid(VRoot), &vd, &adj) ||
      adj != static_cast<VRoot *>(&vd))
    return 46;
  if (!__rustauto_catch_match(&typeid(VDiamond), &typeid(VRight), &vd, &adj) ||
      adj != static_cast<VRight *>(&vd))
    return 47;

  VDiamond *p_vd = &vd;
  if (!__rustauto_catch_match(&typeid(VDiamond *), &typeid(VRoot *), &p_vd, &adj) ||
      adj != static_cast<VRoot *>(&vd))
    return 48;

  return 0;
}

int test_ambiguous_diamond() {
  ADiamond ad;
  AHandle *h = opaque_ptr(static_cast<AHandle *>(&ad));
  ALeft *al = opaque_ptr(static_cast<ALeft *>(&ad));
  ARight *ari = opaque_ptr(static_cast<ARight *>(&ad));
  ARoot *left_root = static_cast<ARoot *>(static_cast<ALeft *>(&ad));
  ARoot *right_root = static_cast<ARoot *>(static_cast<ARight *>(&ad));

  if (left_root == right_root)
    return 50;

  /* __dynamic_cast must reject ambiguous base via find_unique_public_base. */
  if (dynamic_cast<ARoot *>(h) != nullptr)
    return 51;
  if (dynamic_cast<ADiamond *>(h) != &ad)
    return 52;
  if (dynamic_cast<ARight *>(al) != static_cast<ARight *>(&ad))
    return 53;
  if (dynamic_cast<ADiamond *>(ari) != &ad)
    return 54;

  /* __rustauto_catch_match uses find_public_base and returns the first public match. */
  void *adj = nullptr;
  if (!__rustauto_catch_match(&typeid(ADiamond), &typeid(ARoot), &ad, &adj) ||
      adj != left_root)
    return 55;

  ADiamond *p_ad = &ad;
  if (!__rustauto_catch_match(&typeid(ADiamond *), &typeid(ARoot *), &p_ad, &adj) ||
      adj != left_root)
    return 56;

  return 0;
}

int test_private_inheritance() {
  PrivWrap pw;
  AHandle *h = opaque_ptr(static_cast<AHandle *>(&pw));
  SBase *priv_sb = opaque_ptr(pw.as_private_base());

  if (dynamic_cast<SBase *>(h) != nullptr)
    return 60;
  /* priv_sb is not a public subobject of PrivWrap, so cross-cast to AHandle must fail. */
  if (dynamic_cast<AHandle *>(priv_sb) != nullptr)
    return 61;

  void *adj = nullptr;
  if (__rustauto_catch_match(&typeid(PrivWrap), &typeid(SBase), &pw, &adj))
    return 62;
  if (!__rustauto_catch_match(&typeid(PrivWrap), &typeid(AHandle), &pw, &adj) ||
      adj != static_cast<AHandle *>(&pw))
    return 63;

  return 0;
}

int test_null_pointer_catch_matching() {
  void *sentinel = reinterpret_cast<void *>(static_cast<uintptr_t>(0x1234u));

  SLeaf *null_leaf = nullptr;
  void *adj = sentinel;
  if (!__rustauto_catch_match(&typeid(SLeaf *), &typeid(SBase *), &null_leaf, &adj) ||
      adj != nullptr)
    return 70;

  /* Must not dereference null_vd when traversing virtual base VRoot. */
  VDiamond *null_vd = nullptr;
  adj = sentinel;
  if (!__rustauto_catch_match(&typeid(VDiamond *), &typeid(VRoot *), &null_vd, &adj) ||
      adj != nullptr)
    return 71;

  ADiamond *null_ad = nullptr;
  adj = sentinel;
  if (!__rustauto_catch_match(&typeid(ADiamond *), &typeid(ARoot *), &null_ad, &adj) ||
      adj != nullptr)
    return 72;

  PrivWrap *null_pw = nullptr;
  if (__rustauto_catch_match(&typeid(PrivWrap *), &typeid(SBase *), &null_pw, &adj))
    return 73;

  adj = sentinel;
  if (!__rustauto_catch_match(&typeid(SLeaf *), &typeid(void *), &null_leaf, &adj) ||
      adj != nullptr)
    return 74;

  const SLeaf *null_cleaf = nullptr;
  if (__rustauto_catch_match(&typeid(const SLeaf *), &typeid(SBase *), &null_cleaf, &adj))
    return 75;
  adj = sentinel;
  if (!__rustauto_catch_match(&typeid(const SLeaf *), &typeid(const SBase *), &null_cleaf, &adj) ||
      adj != nullptr)
    return 76;

  /* Catch-all (catch_ti == nullptr) passes thrown_obj through unchanged. */
  adj = sentinel;
  if (!__rustauto_catch_match(&typeid(SLeaf *), nullptr, &null_leaf, &adj) ||
      adj != &null_leaf)
    return 77;

  return 0;
}

} // namespace

int main() {
  if (int rc = test_single_inheritance())
    return rc;
  if (int rc = test_multiple_inheritance())
    return rc;
  if (int rc = test_virtual_bases())
    return rc;
  if (int rc = test_ambiguous_diamond())
    return rc;
  if (int rc = test_private_inheritance())
    return rc;
  if (int rc = test_null_pointer_catch_matching())
    return rc;
  return 0;
}
